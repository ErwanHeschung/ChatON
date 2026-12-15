//! Tauri shell: thin commands over `chaton_core::session`. No logic, no crypto here.

#[cfg(debug_assertions)]
mod mock;
mod push;
mod voice;

use std::path::PathBuf;
use std::sync::Arc;

use chaton_core::Error;
use chaton_core::block::{Blocks, Rules};
use chaton_core::community::{
    ChannelEdit, ChannelMessage, Community, CommunityEdit, Member, Update,
};
use chaton_core::dm::Message;
use chaton_core::link::{self, LinkOffer};
use chaton_core::media::Attachment;
use chaton_core::network::Instance;
use chaton_core::nostr::prelude::{EventId, PublicKey, Timestamp};
use chaton_core::presence::Status;
use chaton_core::reads::NotifyLevel;
use chaton_core::report::Report;
use chaton_core::session::{Account, Conversation, Peer, Session};
use chaton_core::voice::{ScreenSource, VoiceState};
use serde::Serialize;
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::{Mutex, oneshot};

#[derive(Default)]
struct App {
    session: Mutex<Option<Arc<Session>>>,
    /// The device link offer in progress on this device, if any.
    link: Mutex<Option<JoinHandle<()>>>,
    /// Answers the pending `link_request`.
    confirm: Mutex<Option<oneshot::Sender<bool>>>,
}

/// What the UI gets on failure: a stable `code` to branch on, and a message.
#[derive(Debug, Clone, Serialize)]
struct CmdError {
    code: &'static str,
    message: String,
}

impl From<Error> for CmdError {
    fn from(e: Error) -> Self {
        let code = match e {
            Error::HandleTaken => "handle_taken",
            Error::NotFound => "not_found",
            Error::KeyMismatch => "key_mismatch",
            Error::WrongCode => "wrong_code",
            Error::WrongPassword => "wrong_password",
            Error::NotInGroup => "not_in_group",
            Error::CodeExpired => "code_expired",
            Error::LinkRefused => "link_refused",
            Error::InvalidInvite => "invalid_invite",
            Error::TooLarge => "too_large",
            Error::NotAllowed => "not_allowed",
            Error::Automod => "automod",
            Error::VoiceDisabled => "voice_disabled",
            Error::Full => "full",
            Error::Voice(_) => "voice",
            Error::ScreenCapture => "screen_capture",
            Error::Invalid(_) | Error::Nostr(_) => "invalid",
            Error::NotDelivered(ref reason) if reason.contains("slow-mode:") => "slow_mode",
            Error::NotDelivered(ref reason) if reason.contains("banned") => "banned",
            // The relay answered no (permissions, unknown account): not a network problem.
            Error::NotDelivered(ref reason)
                if ["restricted:", "invalid:", "duplicate:", "blocked:"]
                    .iter()
                    .any(|p| reason.contains(p)) =>
            {
                "refused"
            }
            Error::Keychain(_) => "keychain",
            Error::Http(_) | Error::Relay(_) | Error::NotDelivered(_) | Error::Server(_) => {
                "network"
            }
            _ => "internal",
        };
        Self {
            code,
            message: e.to_string(),
        }
    }
}

fn internal(e: impl ToString) -> CmdError {
    CmdError {
        code: "internal",
        message: e.to_string(),
    }
}

type Res<T> = Result<T, CmdError>;

/// App data dir, or a sub-directory per `CHATON_PROFILE` to run a second account side by side.
fn data_dir(app: &AppHandle) -> Res<PathBuf> {
    let dir = app.path().app_data_dir().map_err(internal)?;
    Ok(match std::env::var("CHATON_PROFILE") {
        Ok(profile) if !profile.is_empty() => dir.join(profile),
        _ => dir,
    })
}

/// Keeps the session and forwards what comes in to the UI: `dm` events for
/// private messages, `voice` for calls ringing and the room I'm in,
/// `community` events for the rest (see `Update`).
async fn start(app: &AppHandle, state: &App, session: Session) -> Account {
    let session = Arc::new(session);
    let account = session.account().clone();
    let online = session.clone();
    tauri::async_runtime::spawn(async move { online.stay_online().await });
    let (listener, handle) = (session.clone(), app.clone());
    tauri::async_runtime::spawn(async move {
        listener
            .listen(|update| {
                let _ = match update {
                    Update::Dm { message, request } => {
                        if !request {
                            notify(&handle, &listener, &message);
                        }
                        handle.emit("dm", message)
                    }
                    Update::Ring { ref message, .. } => {
                        let body = chaton_core::dm::CALL_TEXT.to_string();
                        alert(&handle, &listener, message.sender, body);
                        handle.emit("voice", update)
                    }
                    voice @ Update::Voice { .. } => {
                        if matches!(voice, Update::Voice { state: None }) {
                            let handle = handle.clone();
                            tauri::async_runtime::spawn(
                                async move { voice::release(&handle).await },
                            );
                        }
                        handle.emit("voice", voice)
                    }
                    moved @ Update::VoiceMove { .. } => handle.emit("voice", moved),
                    online @ Update::Presence { .. } => handle.emit("presence", online),
                    relay @ Update::Relay { .. } => handle.emit("relay", relay),
                    Update::Status { status } => {
                        quiet(&handle, status);
                        handle.emit("presence", Update::Status { status })
                    }
                    Update::ChannelMessage {
                        ref message,
                        notify: Some(ref place),
                        ..
                    } => {
                        let text = match &message.attachment {
                            Some(file) => format!("📎 {}", file.name),
                            None => message.text.chars().take(200).collect(),
                        };
                        alert(
                            &handle,
                            &listener,
                            message.author,
                            format!("{place}\n{text}"),
                        );
                        handle.emit("community", update)
                    }
                    other => handle.emit("community", other),
                };
            })
            .await;
    });
    quiet(app, session.my_status());
    *state.session.lock().await = Some(session);
    account
}

/// Android: pushes stay silent in do not disturb (spec § 12). The push
/// service shows its notification without the app, so it keeps a flag.
fn quiet(_app: &AppHandle, _status: Status) {
    #[cfg(target_os = "android")]
    {
        let plugin = _app.state::<push::Handle<tauri::Wry>>().0.clone();
        let on = _status == Status::Dnd;
        tauri::async_runtime::spawn(async move {
            drop(
                plugin
                    .run_mobile_plugin_async::<()>("quiet", serde_json::json!({ "on": on }))
                    .await,
            );
        });
    }
}

/// Desktop: an OS notification for a message from someone else while the
/// window isn't focused. Android shows a generic one on push instead.
fn notify(app: &AppHandle, session: &Arc<Session>, message: &Message) {
    let body = match &message.attachment {
        Some(file) => format!("📎 {}", file.name),
        // A call notifies when it rings (`Update::Ring`), not as a message.
        None if message.call.is_some() => return,
        None if message.text.is_empty() => return, // a group rename
        None => message.text.chars().take(200).collect(),
    };
    alert(app, session, message.sender, body);
}

fn alert(app: &AppHandle, session: &Arc<Session>, sender: PublicKey, body: String) {
    let focused = app
        .get_webview_window("main")
        .and_then(|w| w.is_focused().ok())
        .unwrap_or(true);
    let dnd = session.my_status() == Status::Dnd;
    if cfg!(mobile) || focused || dnd || sender == session.account().pubkey {
        return;
    }
    let (app, session) = (app.clone(), session.clone());
    tauri::async_runtime::spawn(async move {
        use tauri_plugin_notification::NotificationExt;
        let peer = session.peer(sender).await;
        let who = peer.handle.map_or(peer.npub, |h| format!("@{h}"));
        // The handle stays: a display name alone could be anyone's.
        let title = match peer.display_name {
            Some(name) => format!("{name} ({who})"),
            None => who,
        };
        drop(app.notification().builder().title(title).body(body).show());
    });
}

async fn session(state: &App) -> Res<Arc<Session>> {
    state.session.lock().await.clone().ok_or(CmdError {
        code: "signed_out",
        message: "not signed in".into(),
    })
}

#[tauri::command]
async fn current_account(app: AppHandle, state: State<'_, App>) -> Res<Option<Account>> {
    if let Some(session) = state.session.lock().await.as_ref() {
        return Ok(Some(session.account().clone()));
    }
    match Session::open(&data_dir(&app)?).await? {
        Some(session) => Ok(Some(start(&app, &state, session).await)),
        None => Ok(None),
    }
}

#[tauri::command]
async fn register(
    app: AppHandle,
    state: State<'_, App>,
    instance: String,
    name: String,
) -> Res<Account> {
    let session = Session::register(&data_dir(&app)?, &instance, &name).await?;
    Ok(start(&app, &state, session).await)
}

#[tauri::command]
async fn import_key(
    app: AppHandle,
    state: State<'_, App>,
    handle: String,
    nsec: String,
    password: Option<String>,
) -> Res<Account> {
    let password = password.unwrap_or_default();
    let session = Session::import_key(&data_dir(&app)?, &handle, &nsec, &password).await?;
    Ok(start(&app, &state, session).await)
}

/// New device: gets the key from a signed-in device showing `code`.
#[tauri::command]
async fn link_join(
    app: AppHandle,
    state: State<'_, App>,
    handle: String,
    code: String,
) -> Res<Account> {
    let session = link::join(&data_dir(&app)?, &handle, &code, &device_name()).await?;
    Ok(start(&app, &state, session).await)
}

#[derive(Clone, Serialize)]
struct LinkRequest {
    device_name: String,
}

#[derive(Clone, Serialize)]
struct LinkDone {
    device_name: Option<String>,
    error: Option<CmdError>,
}

/// Signed-in device: returns a code and waits for a new device in the background.
/// Emits `link_request` (answer with `link_confirm`), then `link_done`.
#[tauri::command]
async fn link_offer(app: AppHandle, state: State<'_, App>) -> Res<String> {
    let offer = LinkOffer::new(&session(&state).await?).await?;
    let code = offer.code();
    let task = tauri::async_runtime::spawn(async move {
        let asker = app.clone();
        let confirm = move |device_name| async move {
            let (tx, rx) = oneshot::channel();
            *asker.state::<App>().confirm.lock().await = Some(tx);
            let _ = asker.emit("link_request", LinkRequest { device_name });
            rx.await.unwrap_or(false)
        };
        let done = match offer.run(confirm).await {
            Ok(name) => LinkDone {
                device_name: Some(name),
                error: None,
            },
            Err(e) => LinkDone {
                device_name: None,
                error: Some(e.into()),
            },
        };
        let _ = app.emit("link_done", done);
    });
    if let Some(previous) = state.link.lock().await.replace(task) {
        previous.abort();
    }
    Ok(code)
}

#[tauri::command]
async fn link_confirm(state: State<'_, App>, accept: bool) -> Res<()> {
    if let Some(tx) = state.confirm.lock().await.take() {
        let _ = tx.send(accept);
    }
    Ok(())
}

#[tauri::command]
async fn link_cancel(state: State<'_, App>) -> Res<()> {
    if let Some(task) = state.link.lock().await.take() {
        task.abort();
    }
    Ok(())
}

#[tauri::command]
async fn export_key(state: State<'_, App>) -> Res<String> {
    Ok(session(&state).await?.export_key())
}

/// The key encrypted with `password` (NIP-49): a backup safe to store anywhere.
#[tauri::command]
async fn export_key_encrypted(state: State<'_, App>, password: String) -> Res<String> {
    Ok(session(&state).await?.export_key_encrypted(&password)?)
}

/// Forgets the account on this device (key, account file, local history).
#[tauri::command]
async fn logout(state: State<'_, App>) -> Res<()> {
    let session = state.session.lock().await.take();
    if let Some(session) = session {
        session.logout().await?;
    }
    Ok(())
}

/// Moves my account to another instance, then restarts the session there.
#[tauri::command]
async fn move_instance(
    app: AppHandle,
    state: State<'_, App>,
    instance: String,
    name: String,
) -> Res<Account> {
    let old = session(&state).await?;
    old.move_to(&instance, &name).await?;
    state.session.lock().await.take();
    old.close().await;
    let session = Session::open(&data_dir(&app)?).await?.ok_or(CmdError {
        code: "signed_out",
        message: "account file missing after the move".into(),
    })?;
    Ok(start(&app, &state, session).await)
}

#[derive(Serialize)]
struct Privacy {
    blocks: Blocks,
    rules: Rules,
}

/// My blocks, and what my instance refuses.
#[tauri::command]
async fn privacy(state: State<'_, App>) -> Res<Privacy> {
    let session = session(&state).await?;
    Ok(Privacy {
        blocks: session.blocks().await?,
        rules: session.instance_rules(),
    })
}

/// Blocks (or unblocks) a person or a whole instance, for me only.
#[tauri::command]
async fn set_blocked(
    state: State<'_, App>,
    key: Option<PublicKey>,
    instance: Option<String>,
    blocked: bool,
) -> Res<Blocks> {
    let session = session(&state).await?;
    Ok(match (key, instance, blocked) {
        (Some(key), _, true) => session.block_key(key).await?,
        (Some(key), _, false) => session.unblock_key(key).await?,
        (None, Some(d), true) => session.block_instance(&d).await?,
        (None, Some(d), false) => session.unblock_instance(&d).await?,
        (None, None, _) => session.blocks().await?,
    })
}

/// The instances I know and whether they answer (the network map).
#[tauri::command]
async fn instances(state: State<'_, App>) -> Res<Vec<Instance>> {
    #[allow(unused_mut)]
    let mut all = session(&state).await?.instances().await?;
    #[cfg(debug_assertions)]
    all.extend(mock::instances());
    Ok(all)
}

/// Shown on the other device when linking.
// ponytail: env/`/etc/hostname`, so macOS shows "macos"; use tauri-plugin-os if that matters.
fn device_name() -> String {
    std::env::var("COMPUTERNAME")
        .ok()
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| std::env::consts::OS.to_string())
}

#[tauri::command]
async fn search_handle(state: State<'_, App>, handle: String) -> Res<Peer> {
    Ok(session(&state).await?.search(&handle).await?)
}

#[tauri::command]
async fn peer(state: State<'_, App>, pubkey: PublicKey) -> Res<Peer> {
    Ok(session(&state).await?.peer(pubkey).await)
}

/// 12 groups of 5 digits to compare with theirs (spec § 14).
#[tauri::command]
async fn safety_number(state: State<'_, App>, pubkey: PublicKey) -> Res<String> {
    Ok(session(&state).await?.safety_number(&pubkey))
}

/// Safety numbers compared (or not any more); verified also accepts the key.
#[tauri::command]
async fn set_verified(state: State<'_, App>, pubkey: PublicKey, verified: bool) -> Res<Peer> {
    let session = session(&state).await?;
    session.set_verified(pubkey, verified).await?;
    Ok(session.peer(pubkey).await)
}

/// The new key behind a handle is fine: no more warning.
#[tauri::command]
async fn accept_key(state: State<'_, App>, pubkey: PublicKey) -> Res<Peer> {
    let session = session(&state).await?;
    session.accept_key(pubkey).await?;
    Ok(session.peer(pubkey).await)
}

#[tauri::command]
/// `room`: the conversation's members (me included or not): one person, or a group.
async fn send_dm(
    state: State<'_, App>,
    room: Vec<PublicKey>,
    text: String,
    reply: Option<EventId>,
) -> Res<Message> {
    Ok(session(&state).await?.reply_dm(&room, &text, reply).await?)
}

/// Adds or removes my `emoji` on message `id` of `room` (spec § 5).
#[tauri::command]
async fn react_dm(
    state: State<'_, App>,
    room: Vec<PublicKey>,
    id: EventId,
    emoji: String,
    on: bool,
) -> Res<()> {
    Ok(session(&state)
        .await?
        .react_dm(&room, id, &emoji, on)
        .await?)
}

/// Deletes my message `id` of `room` (spec § 5).
#[tauri::command]
async fn delete_dm(state: State<'_, App>, room: Vec<PublicKey>, id: EventId) -> Res<()> {
    Ok(session(&state).await?.delete_dm(&room, id).await?)
}

/// Creates a group (its first event is its name) or renames it.
#[tauri::command]
async fn name_group(state: State<'_, App>, room: Vec<PublicKey>, subject: String) -> Res<Message> {
    Ok(session(&state).await?.name_group(&room, &subject).await?)
}

/// Messages in `room` disappear `ttl` seconds after they're sent; 0 stops it (spec § 5).
#[tauri::command]
async fn set_dm_timer(state: State<'_, App>, room: Vec<PublicKey>, ttl: u64) -> Res<Message> {
    Ok(session(&state).await?.set_dm_timer(&room, ttl).await?)
}

/// My instance's figures and rules, or null when I'm not one of its admins
/// (spec/federation.md § 6).
#[tauri::command]
async fn admin(state: State<'_, App>) -> Res<Option<chaton_core::admin::AdminView>> {
    Ok(session(&state).await?.admin().await?)
}

/// As an admin, replaces my instance's mode, blocked instances and keys.
#[tauri::command]
async fn set_rules(
    state: State<'_, App>,
    mode: String,
    instances: Vec<String>,
    keys: Vec<String>,
) -> Res<chaton_core::admin::AdminView> {
    Ok(session(&state)
        .await?
        .set_rules(&mode, &instances, &keys)
        .await?)
}

/// As its creator, makes `members` the people of the MLS group `room`
/// (spec § 15). Returns the conversation's new members.
#[tauri::command]
async fn set_room_members(
    state: State<'_, App>,
    room: Vec<PublicKey>,
    members: Vec<PublicKey>,
) -> Res<Vec<PublicKey>> {
    Ok(session(&state)
        .await?
        .set_room_members(&room, &members)
        .await?)
}

/// Leaves the MLS group `room`: its conversation stays, read-only.
#[tauri::command]
async fn leave_room(state: State<'_, App>, room: Vec<PublicKey>) -> Res<()> {
    Ok(session(&state).await?.leave_room(&room).await?)
}

#[tauri::command]
async fn conversations(state: State<'_, App>) -> Res<Vec<Conversation>> {
    Ok(session(&state).await?.conversations().await?)
}

#[tauri::command]
async fn messages(state: State<'_, App>, room: Vec<PublicKey>) -> Res<Vec<Message>> {
    Ok(session(&state).await?.messages(&room).await?)
}

#[tauri::command]
async fn communities(state: State<'_, App>) -> Res<Vec<Community>> {
    Ok(session(&state).await?.communities().await?)
}

#[tauri::command]
async fn create_community(state: State<'_, App>, name: String) -> Res<Community> {
    Ok(session(&state).await?.create_community(&name).await?)
}

#[tauri::command]
async fn join_community(state: State<'_, App>, invite: String) -> Res<Community> {
    Ok(session(&state).await?.join(&invite).await?)
}

#[tauri::command]
async fn leave_community(state: State<'_, App>, community: String) -> Res<()> {
    Ok(session(&state).await?.leave(&community).await?)
}

#[tauri::command]
async fn create_channel(
    state: State<'_, App>,
    community: String,
    name: String,
    voice: bool,
    forum: Option<bool>,
    category: Option<String>,
) -> Res<()> {
    let forum = forum.unwrap_or_default();
    session(&state)
        .await?
        .create_channel(&community, &name, voice, forum, category.as_deref())
        .await?;
    Ok(())
}

#[tauri::command]
async fn edit_channel(
    state: State<'_, App>,
    community: String,
    channel: String,
    edit: ChannelEdit,
) -> Res<()> {
    Ok(session(&state)
        .await?
        .edit_channel(&community, &channel, edit)
        .await?)
}

#[tauri::command]
async fn delete_channel(state: State<'_, App>, community: String, channel: String) -> Res<()> {
    Ok(session(&state)
        .await?
        .delete_channel(&community, &channel)
        .await?)
}

#[tauri::command]
async fn voice_available(state: State<'_, App>, community: String) -> Res<bool> {
    Ok(session(&state).await?.voice_available(&community).await?)
}

#[tauri::command]
async fn join_voice_channel(
    app: AppHandle,
    state: State<'_, App>,
    community: String,
    channel: String,
) -> Res<VoiceState> {
    Ok(session(&state)
        .await?
        .join_voice_channel(&community, &channel, voice::prepare(&app).await)
        .await?)
}

/// A moderator's action in a voice channel (spec § 11, Modération vocale).
#[tauri::command]
async fn moderate_voice(
    state: State<'_, App>,
    community: String,
    channel: String,
    target: PublicKey,
    action: String,
    to: Option<String>,
) -> Res<()> {
    Ok(session(&state)
        .await?
        .moderate_voice(&community, &channel, &target, &action, to.as_deref())
        .await?)
}

/// Calls the conversation `room` (its members, me included or not).
#[tauri::command]
async fn start_call(
    app: AppHandle,
    state: State<'_, App>,
    room: Vec<PublicKey>,
) -> Res<VoiceState> {
    Ok(session(&state)
        .await?
        .start_call(&room, voice::prepare(&app).await)
        .await?)
}

#[tauri::command]
async fn join_call(
    app: AppHandle,
    state: State<'_, App>,
    room: Vec<PublicKey>,
    id: String,
) -> Res<VoiceState> {
    Ok(session(&state)
        .await?
        .join_call(&room, &id, voice::prepare(&app).await)
        .await?)
}

#[tauri::command]
async fn leave_voice(state: State<'_, App>) -> Res<()> {
    Ok(session(&state).await?.leave_voice().await?)
}

#[tauri::command]
async fn set_muted(state: State<'_, App>, muted: bool) -> Res<VoiceState> {
    Ok(session(&state).await?.set_muted(muted).await?)
}

#[tauri::command]
async fn set_deafened(state: State<'_, App>, deafened: bool) -> Res<VoiceState> {
    Ok(session(&state).await?.set_deafened(deafened).await?)
}

#[tauri::command]
async fn voice_state(state: State<'_, App>) -> Res<Option<VoiceState>> {
    Ok(session(&state).await?.voice_state().await)
}

#[tauri::command]
fn can_share_screen() -> bool {
    chaton_core::voice::can_share_screen()
}

/// Empty: the OS shows its own picker, start with no source.
#[tauri::command]
async fn screen_sources() -> Vec<ScreenSource> {
    chaton_core::voice::screen_sources().await
}

#[tauri::command]
async fn start_screen_share(state: State<'_, App>, source: Option<ScreenSource>) -> Res<()> {
    Ok(session(&state).await?.start_screen_share(source).await?)
}

#[tauri::command]
async fn stop_screen_share(state: State<'_, App>) -> Res<()> {
    Ok(session(&state).await?.stop_screen_share().await?)
}

/// Watches `key`'s screen: its images come as JPEG bytes on `images`.
#[tauri::command]
async fn watch_screen(
    state: State<'_, App>,
    key: PublicKey,
    images: tauri::ipc::Channel,
) -> Res<VoiceState> {
    let sink: chaton_core::voice::Sink =
        Arc::new(move |jpeg| drop(images.send(tauri::ipc::InvokeResponseBody::Raw(jpeg))));
    Ok(session(&state)
        .await?
        .watch_screen(Some((key, sink)))
        .await?)
}

#[tauri::command]
async fn stop_watching(state: State<'_, App>) -> Res<VoiceState> {
    Ok(session(&state).await?.watch_screen(None).await?)
}

#[tauri::command]
async fn create_invite(
    state: State<'_, App>,
    community: String,
    expires: u64,
    max_uses: u32,
) -> Res<String> {
    Ok(session(&state)
        .await?
        .invite_with(&community, expires, max_uses)
        .await?)
}

#[tauri::command]
async fn invites(
    state: State<'_, App>,
    community: String,
) -> Res<Vec<chaton_core::community::InviteInfo>> {
    Ok(session(&state).await?.invites(&community).await?)
}

#[tauri::command]
async fn directory(
    state: State<'_, App>,
    instance: String,
) -> Res<Vec<chaton_core::community::DirectoryEntry>> {
    Ok(session(&state).await?.directory(&instance).await?)
}

#[tauri::command]
async fn revoke_invite(state: State<'_, App>, community: String, code: String) -> Res<()> {
    Ok(session(&state)
        .await?
        .revoke_invite(&community, &code)
        .await?)
}

#[tauri::command]
async fn members(state: State<'_, App>, community: String) -> Res<Vec<Member>> {
    Ok(session(&state).await?.members(&community).await?)
}

#[tauri::command]
async fn set_roles(
    state: State<'_, App>,
    community: String,
    pubkey: PublicKey,
    roles: Vec<String>,
) -> Res<()> {
    let roles: Vec<&str> = roles.iter().map(String::as_str).collect();
    Ok(session(&state)
        .await?
        .set_roles(&community, pubkey, &roles)
        .await?)
}

#[tauri::command]
async fn update_community(
    state: State<'_, App>,
    community: String,
    edit: CommunityEdit,
) -> Res<()> {
    Ok(session(&state)
        .await?
        .update_community(&community, edit)
        .await?)
}

#[tauri::command]
async fn delete_community(state: State<'_, App>, community: String) -> Res<()> {
    Ok(session(&state).await?.delete_community(&community).await?)
}

#[tauri::command]
async fn remove_member(
    state: State<'_, App>,
    community: String,
    pubkey: PublicKey,
    reason: String,
) -> Res<()> {
    Ok(session(&state)
        .await?
        .remove_member(&community, pubkey, &reason)
        .await?)
}

#[tauri::command]
async fn ban(
    state: State<'_, App>,
    community: String,
    pubkey: PublicKey,
    reason: String,
) -> Res<()> {
    Ok(session(&state)
        .await?
        .ban(&community, pubkey, &reason)
        .await?)
}

#[tauri::command]
async fn unban(state: State<'_, App>, community: String, pubkey: PublicKey) -> Res<()> {
    Ok(session(&state).await?.unban(&community, pubkey).await?)
}

#[tauri::command]
async fn timeout(
    state: State<'_, App>,
    community: String,
    pubkey: PublicKey,
    until: u64,
    reason: String,
) -> Res<()> {
    Ok(session(&state)
        .await?
        .timeout(&community, pubkey, until, &reason)
        .await?)
}

#[tauri::command]
async fn bans(state: State<'_, App>, community: String) -> Res<Vec<chaton_core::community::Ban>> {
    Ok(session(&state).await?.bans(&community).await?)
}

#[tauri::command]
async fn audit_log(
    state: State<'_, App>,
    community: String,
) -> Res<Vec<chaton_core::community::AuditEntry>> {
    Ok(session(&state).await?.audit_log(&community).await?)
}

#[tauri::command]
async fn channel_messages(state: State<'_, App>, channel: String) -> Res<Vec<ChannelMessage>> {
    Ok(session(&state).await?.channel_messages(&channel).await?)
}

#[tauri::command]
/// `text`, answering `parent` if any, mentioning `mentions` (keys, role ids,
/// `everyone`; spec § 9, Messages).
async fn send_channel(
    state: State<'_, App>,
    community: String,
    channel: String,
    text: String,
    parent: Option<EventId>,
    mentions: Vec<String>,
    thread: Option<EventId>,
) -> Res<ChannelMessage> {
    Ok(session(&state)
        .await?
        .post(&community, &channel, &text, parent, &mentions, thread)
        .await?)
}

#[tauri::command]
async fn mark_read(state: State<'_, App>, channel: String) -> Res<()> {
    Ok(session(&state).await?.mark_read(&channel).await?)
}

#[tauri::command]
async fn set_notify_level(state: State<'_, App>, community: String, level: NotifyLevel) -> Res<()> {
    Ok(session(&state).await?.set_notify_level(&community, level)?)
}

/// Accepts `rules`, the ones `community` shows, on this device.
#[tauri::command]
async fn accept_rules(state: State<'_, App>, community: String, rules: String) -> Res<()> {
    Ok(session(&state).await?.accept_rules(&community, &rules)?)
}

/// Read receipts in DMs are on, for all my devices (spec § 5).
#[tauri::command]
async fn receipts(state: State<'_, App>) -> Res<bool> {
    Ok(session(&state).await?.receipts())
}

#[tauri::command]
async fn set_receipts(state: State<'_, App>, on: bool) -> Res<()> {
    Ok(session(&state).await?.set_receipts(on).await?)
}

/// I've read up to message `id` of the conversation `room`.
#[tauri::command]
async fn read_dm(state: State<'_, App>, room: Vec<PublicKey>, id: EventId) -> Res<()> {
    Ok(session(&state).await?.read_dm(&room, id).await?)
}

/// What the other members of `room` last read.
#[tauri::command]
async fn receipts_in(
    state: State<'_, App>,
    room: Vec<PublicKey>,
) -> Res<Vec<chaton_core::receipt::Receipt>> {
    Ok(session(&state).await?.receipts_in(&room).await?)
}

/// Whether my relay is connected (the "relay" event tells changes).
#[tauri::command]
async fn relay_online(state: State<'_, App>) -> Res<bool> {
    Ok(session(&state).await?.relay_online().await)
}

/// The status I chose, on all my devices (spec § 12).
#[tauri::command]
async fn my_status(state: State<'_, App>) -> Res<Status> {
    Ok(session(&state).await?.my_status())
}

#[tauri::command]
async fn set_status(app: AppHandle, state: State<'_, App>, status: Status) -> Res<()> {
    session(&state).await?.set_status(status).await?;
    quiet(&app, status);
    Ok(())
}

/// No activity for a while, or in the background: online shows idle.
#[tauri::command]
async fn set_away(state: State<'_, App>, away: bool) -> Res<()> {
    Ok(session(&state).await?.set_away(away).await?)
}

#[tauri::command]
async fn delete_message(
    state: State<'_, App>,
    community: String,
    channel: String,
    id: EventId,
) -> Res<()> {
    Ok(session(&state)
        .await?
        .delete_message(&community, &channel, id)
        .await?)
}

/// Reports a channel message to the community's moderators (spec § 9, Modération).
#[tauri::command]
async fn report(
    state: State<'_, App>,
    community: String,
    message: EventId,
    reason: String,
    note: String,
) -> Res<()> {
    Ok(session(&state)
        .await?
        .report(&community, message, &reason, &note)
        .await?)
}

#[tauri::command]
async fn reports(state: State<'_, App>, community: String) -> Res<Vec<Report>> {
    Ok(session(&state).await?.reports(&community).await?)
}

#[tauri::command]
async fn dismiss_report(state: State<'_, App>, id: EventId) -> Res<()> {
    Ok(session(&state).await?.dismiss_report(id)?)
}

/// A file sent by the UI: raw bytes as the IPC body (no JSON), and its
/// metadata as a query string in the `x-meta` header (`name`, `mime`, ids).
struct Upload {
    bytes: Vec<u8>,
    meta: std::collections::HashMap<String, String>,
}

impl Upload {
    fn from(request: &tauri::ipc::Request<'_>) -> Res<Self> {
        let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
            return Err(internal("expected the file as raw bytes"));
        };
        let meta = request
            .headers()
            .get("x-meta")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        let url = tauri::Url::parse(&format!("meta:?{meta}")).map_err(internal)?;
        Ok(Self {
            bytes: bytes.clone(),
            meta: url.query_pairs().into_owned().collect(),
        })
    }

    fn get(&self, key: &str) -> Res<&str> {
        self.meta
            .get(key)
            .map(String::as_str)
            .ok_or_else(|| internal(format!("missing {key}")))
    }
}

#[tauri::command]
async fn send_dm_file(state: State<'_, App>, request: tauri::ipc::Request<'_>) -> Res<Message> {
    let file = Upload::from(&request)?;
    let room = file
        .get("room")?
        .split(',')
        .map(PublicKey::from_hex)
        .collect::<Result<Vec<_>, _>>()
        .map_err(internal)?;
    Ok(session(&state)
        .await?
        .send_dm_file(&room, &file.bytes, file.get("mime")?, file.get("name")?)
        .await?)
}

/// Replaces the text and mentions of my message `id` of `channel` (spec § 9).
#[tauri::command]
async fn edit_message(
    state: State<'_, App>,
    community: String,
    channel: String,
    id: EventId,
    text: String,
    mentions: Vec<String>,
) -> Res<()> {
    Ok(session(&state)
        .await?
        .edit_message(&community, &channel, id, &text, &mentions)
        .await?)
}

/// Replaces the text of my message `id` in the conversation `room` (spec § 5).
#[tauri::command]
async fn edit_dm(
    state: State<'_, App>,
    room: Vec<PublicKey>,
    id: EventId,
    text: String,
) -> Res<Message> {
    Ok(session(&state).await?.edit_dm(&room, id, &text).await?)
}

/// I'm typing in `channel` (spec § 9): an ephemeral signal.
#[tauri::command]
async fn typing_in_channel(state: State<'_, App>, community: String, channel: String) -> Res<()> {
    Ok(session(&state)
        .await?
        .typing_in_channel(&community, &channel)
        .await?)
}

/// I'm typing in the conversation `room` (spec § 5): an ephemeral signal.
#[tauri::command]
async fn typing_in_dm(state: State<'_, App>, room: Vec<PublicKey>) -> Res<()> {
    Ok(session(&state).await?.typing_in_dm(&room).await?)
}

/// Opens a link from a message in the system browser: http and https only.
#[tauri::command]
fn open_link(app: tauri::AppHandle, url: String) -> Res<()> {
    use tauri_plugin_opener::OpenerExt;
    let parsed = tauri::Url::parse(&url).map_err(internal)?;
    if !["http", "https"].contains(&parsed.scheme()) {
        return Err(internal("not a web link"));
    }
    app.opener()
        .open_url(parsed.as_str(), None::<&str>)
        .map_err(internal)
}

/// My messages that contain `query`, newest first (on this device).
#[tauri::command]
async fn search_messages(
    state: State<'_, App>,
    query: String,
) -> Res<Vec<chaton_core::search::Hit>> {
    Ok(session(&state).await?.search_messages(&query).await?)
}

/// Asks `question` in `channel` (spec § 9, Sondage).
#[tauri::command]
async fn post_poll(
    state: State<'_, App>,
    community: String,
    channel: String,
    question: String,
    options: Vec<String>,
    multiple: bool,
    ends_at: Option<u64>,
) -> Res<ChannelMessage> {
    let ends_at = ends_at.map(Timestamp::from);
    Ok(session(&state)
        .await?
        .post_poll(&community, &channel, &question, &options, multiple, ends_at)
        .await?)
}

/// Opens a topic in forum `channel` (spec § 9, Forum).
#[tauri::command]
async fn post_topic(
    state: State<'_, App>,
    community: String,
    channel: String,
    subject: String,
    text: String,
) -> Res<ChannelMessage> {
    Ok(session(&state)
        .await?
        .post_topic(&community, &channel, &subject, &text)
        .await?)
}

/// Announces an event in `channel` (spec § 9, Événement).
#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn post_event(
    state: State<'_, App>,
    community: String,
    channel: String,
    title: String,
    text: String,
    start: u64,
    end: Option<u64>,
    location: Option<String>,
) -> Res<ChannelMessage> {
    let (start, end) = (Timestamp::from(start), end.map(Timestamp::from));
    Ok(session(&state)
        .await?
        .post_event(
            &community,
            &channel,
            &title,
            &text,
            start,
            end,
            location.as_deref(),
        )
        .await?)
}

/// Answers event `id`: `accepted`, `tentative` or `declined`.
#[tauri::command]
async fn rsvp(
    state: State<'_, App>,
    community: String,
    channel: String,
    id: EventId,
    status: String,
) -> Res<()> {
    Ok(session(&state)
        .await?
        .rsvp(&community, &channel, id, &status)
        .await?)
}

/// The events of `community` not over yet, soonest first.
#[tauri::command]
async fn upcoming_events(state: State<'_, App>, community: String) -> Res<Vec<ChannelMessage>> {
    Ok(session(&state).await?.upcoming_events(&community).await?)
}

/// Votes for `choices` on poll `id`; none takes my vote back.
#[tauri::command]
async fn vote(
    state: State<'_, App>,
    community: String,
    channel: String,
    id: EventId,
    choices: Vec<String>,
) -> Res<()> {
    Ok(session(&state)
        .await?
        .vote(&community, &channel, id, &choices)
        .await?)
}

/// Adds (`on`) or takes back my `emoji` on message `id`.
#[tauri::command]
async fn react(
    state: State<'_, App>,
    community: String,
    channel: String,
    id: EventId,
    emoji: String,
    on: bool,
) -> Res<()> {
    let session = session(&state).await?;
    if on {
        session.react(&community, &channel, id, &emoji).await?;
    } else {
        session.unreact(&community, &channel, id, &emoji).await?;
    }
    Ok(())
}

#[tauri::command]
async fn set_pinned(
    state: State<'_, App>,
    community: String,
    channel: String,
    id: EventId,
    pinned: bool,
) -> Res<()> {
    Ok(session(&state)
        .await?
        .set_pinned(&community, &channel, id, pinned)
        .await?)
}

#[tauri::command]
async fn send_channel_file(
    state: State<'_, App>,
    request: tauri::ipc::Request<'_>,
) -> Res<ChannelMessage> {
    let file = Upload::from(&request)?;
    Ok(session(&state)
        .await?
        .send_file(
            file.get("community")?,
            file.get("channel")?,
            &file.bytes,
            file.get("mime")?,
            file.get("name")?,
            file.get("caption").unwrap_or_default(),
        )
        .await?)
}

/// My display name, empty to remove it.
#[tauri::command]
async fn set_display_name(state: State<'_, App>, name: String) -> Res<()> {
    Ok(session(&state).await?.set_display_name(&name).await?)
}

#[tauri::command]
async fn set_profile_picture(state: State<'_, App>, request: tauri::ipc::Request<'_>) -> Res<()> {
    let file = Upload::from(&request)?;
    let mime = file.get("mime")?.to_string();
    Ok(session(&state)
        .await?
        .set_profile_picture(file.bytes, &mime)
        .await?)
}

/// My bio, banner and card style (spec § 3).
#[tauri::command]
async fn set_profile(
    state: State<'_, App>,
    about: String,
    banner: Option<String>,
    style: chaton_core::profile::Style,
) -> Res<()> {
    Ok(session(&state)
        .await?
        .set_profile(&about, banner, style)
        .await?)
}

/// A public image for my profile (banner, layer), on my instance: its URL.
#[tauri::command]
async fn upload_profile_image(
    state: State<'_, App>,
    request: tauri::ipc::Request<'_>,
) -> Res<String> {
    let file = Upload::from(&request)?;
    let mime = file.get("mime")?.to_string();
    Ok(session(&state)
        .await?
        .upload_profile_image(file.bytes, &mime)
        .await?)
}

#[tauri::command]
async fn set_community_picture(state: State<'_, App>, request: tauri::ipc::Request<'_>) -> Res<()> {
    let file = Upload::from(&request)?;
    let (community, mime) = (
        file.get("community")?.to_string(),
        file.get("mime")?.to_string(),
    );
    let banner = file.get("banner").is_ok();
    Ok(session(&state)
        .await?
        .set_community_picture(&community, file.bytes, &mime, banner)
        .await?)
}

#[tauri::command]
async fn add_community_emoji(state: State<'_, App>, request: tauri::ipc::Request<'_>) -> Res<()> {
    let file = Upload::from(&request)?;
    let (community, name, mime) = (
        file.get("community")?.to_string(),
        file.get("name")?.to_string(),
        file.get("mime")?.to_string(),
    );
    Ok(session(&state)
        .await?
        .add_community_emoji(&community, &name, file.bytes, &mime)
        .await?)
}

#[tauri::command]
async fn remove_community_emoji(state: State<'_, App>, community: String, name: String) -> Res<()> {
    Ok(session(&state)
        .await?
        .remove_community_emoji(&community, &name)
        .await?)
}

/// Decrypted bytes, as an `ArrayBuffer` for the UI. `explicit`: the user clicked.
#[tauri::command]
async fn open_attachment(
    state: State<'_, App>,
    attachment: Attachment,
    explicit: bool,
) -> Res<tauri::ipc::Response> {
    let bytes = session(&state)
        .await?
        .open_attachment(&attachment, explicit)
        .await?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
async fn picture(state: State<'_, App>, url: String) -> Res<tauri::ipc::Response> {
    let bytes = session(&state).await?.picture(&url).await?;
    Ok(tauri::ipc::Response::new(bytes))
}

/// The GIF provider my instance relays, `None` without one.
#[tauri::command]
async fn gif_provider(state: State<'_, App>) -> Res<Option<String>> {
    Ok(session(&state).await?.gif_provider().await?)
}

#[tauri::command]
async fn gif_search(
    state: State<'_, App>,
    query: String,
    pos: String,
) -> Res<chaton_core::gif::GifPage> {
    Ok(session(&state).await?.gif_search(&query, &pos).await?)
}

#[tauri::command]
async fn gif_image(state: State<'_, App>, token: String) -> Res<tauri::ipc::Response> {
    let bytes = session(&state).await?.gif_image(&token).await?;
    Ok(tauri::ipc::Response::new(bytes))
}

/// Writes the decrypted file where the user chose (dialog `save()`).
#[tauri::command]
async fn save_attachment(state: State<'_, App>, attachment: Attachment, path: PathBuf) -> Res<()> {
    let bytes = session(&state)
        .await?
        .open_attachment(&attachment, true)
        .await?;
    std::fs::write(path, bytes).map_err(internal)
}

/// Android: asks UnifiedPush for this device's endpoint and registers it on my
/// instance (spec/federation.md). `no_distributor`: install ntfy (or another).
#[tauri::command]
async fn enable_push(app: AppHandle, state: State<'_, App>) -> Res<()> {
    #[cfg(target_os = "android")]
    {
        use tauri::plugin::mobile::PluginInvokeError;
        let session = session(&state).await?;
        let vapid = session.vapid_key().await?;
        let plugin = app.state::<push::Handle<tauri::Wry>>();
        let endpoint: chaton_core::push::Endpoint = plugin
            .0
            .run_mobile_plugin_async("register", serde_json::json!({ "vapid": vapid }))
            .await
            .map_err(|e| match e {
                PluginInvokeError::InvokeRejected(r)
                    if r.code.as_deref() == Some("no_distributor") =>
                {
                    CmdError {
                        code: "no_distributor",
                        message: r.message.unwrap_or_default(),
                    }
                }
                other => internal(other),
            })?;
        session.push_register(&endpoint).await?;
        Ok(())
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, state);
        Err(CmdError {
            code: "unsupported",
            message: "push is for Android; desktop notifies while running".into(),
        })
    }
}

/// Registers the OS keychain as `keyring-core`'s default store (CLAUDE.md, Secrets).
fn keychain() -> Result<(), keyring_core::Error> {
    #[cfg(target_os = "android")]
    keyring_core::set_default_store(android_native_keyring_store::Store::new()?);
    #[cfg(target_os = "linux")]
    keyring_core::set_default_store(zbus_secret_service_keyring_store::store::Store::new()?);
    #[cfg(target_os = "windows")]
    keyring_core::set_default_store(windows_native_keyring_store::store::Store::new()?);
    #[cfg(target_os = "macos")]
    keyring_core::set_default_store(apple_native_keyring_store::keychain::Store::new()?);
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
/// WebKitGTK has no microphone by default: no `navigator.mediaDevices`, so voice
/// messages (MediaRecorder in the page) can't record. Turn it on, and grant the
/// microphone when the page asks; a request with the camera or the screen is
/// left to WebKit, which denies it (calls capture natively, through LiveKit).
#[cfg(target_os = "linux")]
fn enable_microphone(app: &tauri::App) {
    use tauri::Manager;
    use webkit2gtk::glib::Cast;
    use webkit2gtk::{
        PermissionRequestExt, SettingsExt, UserMediaPermissionRequest,
        UserMediaPermissionRequestExt, WebViewExt,
    };
    for window in app.webview_windows().values() {
        let done = window.with_webview(|webview| {
            let view = webview.inner();
            if let Some(settings) = WebViewExt::settings(&view) {
                settings.set_enable_media_stream(true);
            }
            view.connect_permission_request(|_, request| {
                match request.downcast_ref::<UserMediaPermissionRequest>() {
                    Some(media) if media.is_for_audio_device() && !media.is_for_video_device() => {
                        request.allow();
                        true
                    }
                    _ => false,
                }
            });
        });
        if let Err(e) = done {
            eprintln!("microphone not enabled: {e}");
        }
    }
}

pub fn run() {
    // No keychain = no account can be saved; the UI shows the error on register.
    if let Err(e) = keychain() {
        eprintln!("keychain unavailable: {e}");
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(push::init())
        .plugin(voice::init())
        .manage(App::default())
        .setup(|_app| {
            #[cfg(target_os = "linux")]
            enable_microphone(_app);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            current_account,
            relay_online,
            register,
            import_key,
            export_key_encrypted,
            link_join,
            link_offer,
            link_confirm,
            link_cancel,
            export_key,
            logout,
            move_instance,
            privacy,
            set_blocked,
            instances,
            search_handle,
            peer,
            safety_number,
            set_verified,
            accept_key,
            send_dm,
            name_group,
            set_dm_timer,
            admin,
            set_rules,
            set_room_members,
            leave_room,
            conversations,
            messages,
            communities,
            create_community,
            join_community,
            leave_community,
            create_channel,
            edit_channel,
            delete_channel,
            voice_available,
            join_voice_channel,
            start_call,
            join_call,
            leave_voice,
            set_muted,
            set_deafened,
            voice_state,
            can_share_screen,
            screen_sources,
            start_screen_share,
            stop_screen_share,
            watch_screen,
            stop_watching,
            create_invite,
            members,
            set_roles,
            remove_member,
            invites,
            directory,
            react,
            edit_message,
            edit_dm,
            search_messages,
            open_link,
            typing_in_channel,
            typing_in_dm,
            mark_read,
            set_notify_level,
            accept_rules,
            my_status,
            set_status,
            receipts,
            set_receipts,
            read_dm,
            receipts_in,
            set_away,
            set_pinned,
            moderate_voice,
            revoke_invite,
            ban,
            unban,
            timeout,
            bans,
            audit_log,
            update_community,
            delete_community,
            channel_messages,
            send_channel,
            delete_message,
            react_dm,
            delete_dm,
            report,
            reports,
            dismiss_report,
            send_dm_file,
            send_channel_file,
            set_profile_picture,
            set_profile,
            upload_profile_image,
            set_display_name,
            set_community_picture,
            post_poll,
            post_topic,
            vote,
            post_event,
            rsvp,
            upcoming_events,
            add_community_emoji,
            remove_community_emoji,
            open_attachment,
            picture,
            gif_provider,
            gif_search,
            gif_image,
            save_attachment,
            enable_push,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
