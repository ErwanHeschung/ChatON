//! A signed-in account: relay connection, local event store, directory and DMs.
//!
//! Step 4 scope: one relay per user, the one of their instance (ROADMAP).
//! Only encrypted gift wraps are stored on disk; messages are decrypted on read.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use nostr::event::FinalizeEvent;
use nostr::nips::nip05::{Nip05Address, Nip05Profile};
use nostr::nips::nip98::{HttpData, HttpMethod, Sha256Hash};
use nostr_sdk::prelude::{
    Client, ClientNotification, Event, Filter, Keys, Kind, Metadata, Monitor, MonitorNotification,
    PublicKey, RelayStatus, RelayUrl, ReqTarget, SignerAuthenticator, StreamExt, SubscriptionId,
    Tag, Timestamp, ToBech32, Url,
};
use nostr_sqlite::prelude::NostrSqlite;
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::community::Update;
use crate::dm::{self, Message};
use crate::identity::Identity;
use crate::media::{self, Attachment};
use crate::{Error, Result, event};

const ACCOUNT_FILE: &str = "account.json";
/// An encrypted key export's password, in characters at least.
pub const MIN_PASSWORD: usize = 8;
const EVENTS_DB: &str = "events.db";
/// Downloaded files, as downloaded (attachments stay encrypted).
const MEDIA_DIR: &str = "media";
pub(crate) const TIMEOUT: Duration = Duration::from_secs(10);
/// NIP-59 backdates gift wraps up to 2 days: resync from that far before the last one.
const GIFT_WRAP_JITTER_SECS: u64 = 2 * 24 * 3600;

/// The local account. Not secret: the key itself is in the keychain under `handle`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Account {
    /// `pseudo@instance`
    pub handle: String,
    pub relay: String,
    pub pubkey: PublicKey,
    pub npub: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Peer {
    /// Verified `pseudo@instance` (NIP-05 maps it back to `pubkey`), if any.
    pub handle: Option<String>,
    pub pubkey: PublicKey,
    pub npub: String,
    /// Profile picture, only if hosted by the peer's own instance (spec § 10).
    pub picture: Option<String>,
    /// Free name from their profile (`display_name`), not unique: never shown
    /// without the handle (or npub) next to it.
    pub display_name: Option<String>,
    /// Bio, banner and card style (spec § 3), images only if hosted by the peer's
    /// own instance, like `picture`.
    pub about: Option<String>,
    pub banner: Option<String>,
    pub style: crate::profile::Style,
    /// I compared our safety numbers (spec § 14).
    pub verified: bool,
    /// Its handle used to lead to another key, that I haven't let go: maybe
    /// not the same person (spec § 14).
    pub key_changed: bool,
    #[serde(skip)]
    pub relays: Vec<RelayUrl>,
}

/// A 1:1 or a group (spec § 5): its members, its latest name, its latest message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Conversation {
    pub room: Vec<PublicKey>,
    /// Its MLS room, if any (spec § 15): the same while its members change.
    pub id: Option<String>,
    /// Who may change its members: the MLS room's creator.
    pub owner: Option<PublicKey>,
    /// I left this group, or was taken out: read-only (spec § 15).
    pub left: bool,
    pub subject: Option<String>,
    pub last: Message,
    /// A message request: I never wrote in this room (spec protocol § 5).
    pub request: bool,
}

pub struct Session {
    dir: PathBuf,
    pub(crate) keys: Keys,
    account: Account,
    pub(crate) client: Client,
    peers: Mutex<HashMap<PublicKey, Peer>>,
    /// Handles senders claim in their messages (unverified, see `peer`).
    hints: Mutex<HashMap<PublicKey, String>>,
    /// Where each contact gets DMs (their 10050), once looked up this session.
    inboxes: Mutex<HashMap<PublicKey, Vec<String>>>,
    /// My instance's rules (spec federation § 6).
    pub(crate) rules: Mutex<crate::block::Rules>,
    /// NIP-11 `self` key per community relay (see `community`).
    pub(crate) relay_keys: Mutex<HashMap<String, PublicKey>>,
    /// Serializes `community::resubscribe` (close, then open the same id).
    pub(crate) resubscribing: tokio::sync::Mutex<()>,
    /// Updates not coming from a relay (voice), merged into `listen`.
    pub(crate) updates: tokio::sync::broadcast::Sender<Update>,
    /// What I've read, how communities notify me (`reads.json`).
    pub(crate) reads: Mutex<crate::reads::Reads>,
    /// My status and who I see online (spec § 12).
    pub(crate) presence: Mutex<crate::presence::State>,
    /// My 10009 as last read (its id): communities and metadata keys (spec § 13).
    pub(crate) listed: Mutex<Option<(nostr::prelude::EventId, Vec<crate::community::Listed>)>>,
    /// My MLS groups (spec § 13), and one sync of them at a time.
    pub(crate) mls: Mutex<crate::mls::Mls>,
    /// DM rooms I follow, by id (spec § 15), and who has no key package (NIP-17 then).
    pub(crate) rooms: Mutex<HashMap<String, crate::room::Room>>,
    pub(crate) no_key_package: Mutex<std::collections::HashSet<PublicKey>>,
    /// Keys I checked, the key behind each handle (spec § 14).
    pub(crate) trust: Mutex<crate::trust::Trust>,
    pub(crate) mls_sync: tokio::sync::Mutex<()>,
    /// The voice channel or call I'm in (one at a time).
    #[cfg(feature = "voice")]
    pub(crate) voice: crate::voice::Slot,
}

impl Session {
    /// Creates a key, claims `name` on `instance` (NIP-98), stores the key in the
    /// keychain and publishes the profile and relay lists.
    pub async fn register(dir: &Path, instance: &str, name: &str) -> Result<Self> {
        let identity = Identity::generate();
        let account = claim(identity.keys(), instance, name).await?;
        let session = Self::create(dir, identity, account).await?;
        session.publish_profile(&session.account, &[]).await?;
        Ok(session)
    }

    /// Moves my account to another instance (spec federation § 4): claims
    /// `name` there with my key, publishes my profile and relay lists on both
    /// instances, copies my lists (communities, blocks) to the new one, then
    /// saves the new account. Close this session and `open` again afterwards.
    /// Each step can be replayed: an interrupted move resumes.
    pub async fn move_to(&self, instance: &str, name: &str) -> Result<Account> {
        let new = match claim(&self.keys, instance, name).await {
            Ok(account) => account,
            // Already mine there (a move that stopped half-way): carry on.
            Err(Error::HandleTaken) => {
                let host = host(&Url::parse(instance).map_err(|e| Error::Invalid(e.to_string()))?)?;
                let peer = resolve(&format!("{name}@{host}")).await?;
                if peer.pubkey != self.account.pubkey {
                    return Err(Error::HandleTaken);
                }
                account_for(&peer.handle.ok_or(Error::NotFound)?, &self.keys)?
            }
            Err(e) => return Err(e),
        };
        self.client.add_relay(new.relay.as_str()).await?;
        self.client.connect_relay(new.relay.as_str()).await?;
        // My lists, as signed, to the new relay.
        let mine = Filter::new().author(self.account.pubkey).kinds([
            Kind::SimpleGroups,
            Kind::MuteList,
            Kind::ApplicationSpecificData,
        ]);
        for ev in self.client.database().query(mine).await? {
            drop(self.client.send_event(&ev).to([new.relay.as_str()]).await);
        }
        self.publish_profile(&new, &[self.account.relay.as_str()])
            .await?;
        drop(self.push_unregister().await);
        Identity::from_nsec(&self.export_key())?.save(&new.handle)?;
        std::fs::write(
            self.dir.join(ACCOUNT_FILE),
            serde_json::to_vec_pretty(&new)?,
        )?;
        if new.handle != self.account.handle {
            drop(Identity::delete(&self.account.handle));
        }
        Ok(new)
    }
}

/// Claims `name` on `instance` for `keys` (NIP-98): the account it gives.
async fn claim(keys: &Keys, instance: &str, name: &str) -> Result<Account> {
    {
        let instance = Url::parse(instance).map_err(|e| Error::Invalid(e.to_string()))?;
        let claim_url = instance
            .join("/api/handle")
            .map_err(|e| Error::Invalid(e.to_string()))?;
        let body = serde_json::json!({ "name": name }).to_string();
        let auth = HttpData::new(claim_url.clone(), HttpMethod::POST)
            .payload(Sha256Hash::from_byte_array(Sha256::digest(&body).into()))
            .to_authorization(keys)
            .await?;
        let resp = http()
            .post(claim_url)
            .header("Authorization", auth)
            .header("Content-Type", "application/json")
            .body(body)
            .send()
            .await?;
        match resp.status() {
            StatusCode::CREATED => {}
            StatusCode::CONFLICT => return Err(Error::HandleTaken),
            StatusCode::BAD_REQUEST => return Err(Error::Invalid(resp.text().await?)),
            status => return Err(Error::Server(format!("{status}: {}", resp.text().await?))),
        }
        #[derive(Deserialize)]
        struct Claimed {
            name: String,
        }
        let claimed: Claimed = resp.json().await?;
        account_for(&format!("{}@{}", claimed.name, host(&instance)?), keys)
    }
}

/// The account of `handle` (`name@host`): its relay is its instance's.
fn account_for(handle: &str, keys: &Keys) -> Result<Account> {
    let url = instance_url(handle).ok_or_else(|| Error::Invalid(handle.into()))?;
    let pubkey = keys.public_key();
    Ok(Account {
        handle: handle.to_string(),
        relay: url.replacen("http", "ws", 1),
        pubkey,
        npub: npub(&pubkey),
    })
}

impl Session {
    /// Imports an existing key for `handle`: an `nsec`, or an `ncryptsec` and
    /// its `password` (NIP-49). The directory must map the handle to it.
    pub async fn import_key(dir: &Path, handle: &str, key: &str, password: &str) -> Result<Self> {
        let identity = Identity::parse(key, password)?;
        let peer = resolve(handle).await?;
        if peer.pubkey != identity.public_key() {
            return Err(Error::KeyMismatch);
        }
        let relay = peer.relays.first().ok_or(Error::NotFound)?;
        let account = Account {
            handle: peer.handle.ok_or(Error::NotFound)?,
            relay: relay.to_string(),
            pubkey: identity.public_key(),
            npub: identity.npub(),
        };
        Self::create(dir, identity, account).await
    }

    /// Reopens the account saved in `dir`, if any. Local only, so it opens
    /// with no network: `stay_online` then reaches the relay.
    pub async fn open(dir: &Path) -> Result<Option<Self>> {
        let raw = match std::fs::read(dir.join(ACCOUNT_FILE)) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let account: Account = serde_json::from_slice(&raw)?;
        let identity = Identity::load(&account.handle)?;
        Ok(Some(
            Self::local(dir, identity.keys().clone(), account).await?,
        ))
    }

    async fn create(dir: &Path, identity: Identity, account: Account) -> Result<Self> {
        std::fs::create_dir_all(dir)?;
        forget_others(dir, &account.pubkey)?;
        identity.save(&account.handle)?;
        std::fs::write(dir.join(ACCOUNT_FILE), serde_json::to_vec_pretty(&account)?)?;
        let session = Self::local(dir, identity.keys().clone(), account).await?;
        session.online().await?;
        Ok(session)
    }

    /// The local database and MLS state; the relay connects in the background.
    async fn local(dir: &Path, keys: Keys, account: Account) -> Result<Self> {
        let db = open_db(dir, &keys).await?;
        let client = Client::builder()
            .authenticator(SignerAuthenticator::new(keys.clone()))
            .database(db)
            .monitor(Monitor::new(16))
            .build();
        client.add_relay(account.relay.as_str()).await?;
        client.connect().await;
        let mls = crate::mls::Mls::open(dir, &keys)?;
        Ok(Self {
            dir: dir.to_path_buf(),
            keys,
            account,
            client,
            peers: Mutex::new(HashMap::new()),
            hints: Mutex::new(HashMap::new()),
            inboxes: Mutex::new(HashMap::new()),
            rules: Mutex::new(crate::block::Rules::default()),
            relay_keys: Mutex::new(HashMap::new()),
            resubscribing: tokio::sync::Mutex::new(()),
            updates: tokio::sync::broadcast::channel(64).0,
            reads: Mutex::new(crate::reads::Reads::load(dir)),
            presence: Mutex::new(crate::presence::State::new()?),
            listed: Mutex::new(None),
            mls: Mutex::new(mls),
            trust: Mutex::new(crate::trust::Trust::load(dir)),
            rooms: Mutex::new(HashMap::new()),
            no_key_package: Mutex::new(std::collections::HashSet::new()),
            mls_sync: tokio::sync::Mutex::new(()),
            #[cfg(feature = "voice")]
            voice: Default::default(),
        })
    }

    /// `online`, again and again until it works or the session closes.
    pub async fn stay_online(&self) {
        let mut wait = Duration::from_secs(2);
        while !self.client.is_shutdown() {
            if self.online().await.is_ok() {
                return;
            }
            tokio::time::sleep(wait).await;
            wait = (wait * 2).min(Duration::from_secs(60));
        }
    }

    /// Whether my relay is connected right now (`Update::Relay` tells changes).
    pub async fn relay_online(&self) -> bool {
        matches!(
            self.client.relay(self.account.relay.as_str()).await,
            Ok(Some(relay)) if relay.status() == RelayStatus::Connected
        )
    }

    /// Catches up with my relay and subscribes: DMs since the last one I have,
    /// my communities and rooms. Safe to run again: subscriptions keep their ids.
    async fn online(&self) -> Result<()> {
        self.client.connect().and_wait(TIMEOUT).await;
        let keys = &self.keys;
        let client = &self.client;
        // Gift wraps addressed to me, since the last one we have (minus NIP-59 jitter).
        // Fetched pages are saved by nostr-sdk; the subscription then keeps us live.
        let mut filter = Filter::new().kind(Kind::GiftWrap).pubkey(keys.public_key());
        let stored = client.database().query(filter.clone().limit(1)).await?;
        if let Some(last) = stored.iter().map(|e| e.created_at).max() {
            let since = last.as_secs().saturating_sub(GIFT_WRAP_JITTER_SECS);
            filter = filter.since(Timestamp::from_secs(since));
        }
        backfill(filter.clone(), |f| async move {
            let events = client.fetch_events(f).timeout(TIMEOUT).await?;
            Ok(events.into_iter().collect())
        })
        .await?;
        client
            .subscribe(filter)
            .with_id(SubscriptionId::new("dm"))
            .await?;
        // Typing in DMs (spec § 5): ephemeral, live only.
        client
            .subscribe(
                Filter::new()
                    .kind(crate::typing::EPHEMERAL_WRAP)
                    .pubkey(keys.public_key()),
            )
            .with_id(SubscriptionId::new("typing"))
            .await?;

        let rules = crate::block::Rules::fetch(&self.account.relay).await;
        if let Ok(mut mine) = self.rules.lock() {
            *mine = rules;
        }
        self.sync_communities().await?;
        // Not fatal: messages still come in, the next start tries again.
        drop(self.check_relay_lists().await);
        drop(self.publish_key_package().await);
        drop(self.sync_rooms().await);
        // The app may have read my communities before the relay answered (it
        // opens offline): it reads them again now.
        drop(self.updates.send(crate::community::Update::Communities));
        Ok(())
    }

    /// My profile (0) and relay lists (10002, 10050) for `account`, sent to its
    /// relay and to `also`. The profile starts over: a picture stays behind.
    /// My display name stays; the picture doesn't (it's on my old instance).
    async fn publish_profile(&self, account: &Account, also: &[&str]) -> Result<()> {
        let (last, mut profile) = self.my_profile().await;
        profile.name = account.handle.split('@').next().map(str::to_string);
        profile.nip05 = Some(account.handle.clone());
        profile.picture = None;
        profile.banner = None;
        let mut style = crate::profile::Style::read(&profile);
        style.layers.clear();
        style.write(&mut profile);
        let profile = profile_event(&self.keys, &profile, last)?;
        self.publish_relay_lists(account, also, Some(profile)).await
    }

    /// My bio, banner and card style (spec § 3). Images must be on my instance
    /// (`upload_profile_image`); invalid layers and colors are dropped.
    pub async fn set_profile(
        &self,
        about: &str,
        banner: Option<String>,
        style: crate::profile::Style,
    ) -> Result<()> {
        let hosts: Vec<String> = media::host(&self.account.relay).into_iter().collect();
        if let Some(url) = &banner
            && media::allowed(url, &hosts).is_none()
        {
            return Err(Error::Invalid("banner not on my instance".into()));
        }
        let style = style.clean(&hosts);
        self.edit_profile(|p| {
            p.about = crate::profile::about(about);
            p.banner = banner;
            style.write(p);
        })
        .await
    }

    /// Uploads a public image (banner, layer) to my instance: its URL.
    pub async fn upload_profile_image(&self, bytes: Vec<u8>, mime: &str) -> Result<String> {
        if bytes.len() > media::MAX_SIZE {
            return Err(Error::TooLarge);
        }
        media::upload(&self.keys, &self.account.relay, bytes, mime).await
    }

    /// My latest profile (kind 0) on my relay, and when it was made.
    async fn my_profile(&self) -> (Option<Timestamp>, Metadata) {
        let mine = Filter::new()
            .author(self.account.pubkey)
            .kind(Kind::Metadata)
            .limit(1);
        let target = ReqTarget::single(self.account.relay.as_str(), [mine]);
        let events = self.client.fetch_events(target).timeout(TIMEOUT).await;
        match events.ok().as_ref().and_then(|e| e.first()) {
            Some(ev) => (
                Some(ev.created_at),
                Metadata::from_json(&ev.content).unwrap_or_default(),
            ),
            None => (None, Metadata::default()),
        }
    }

    /// Changes my profile and republishes it, keeping what `edit` doesn't touch.
    async fn edit_profile(&self, edit: impl FnOnce(&mut Metadata)) -> Result<()> {
        let (last, mut profile) = self.my_profile().await;
        profile.name = self.account.handle.split('@').next().map(str::to_string);
        profile.nip05 = Some(self.account.handle.clone());
        edit(&mut profile);
        let ev = profile_event(&self.keys, &profile, last)?;
        let out = self
            .client
            .send_event(&ev)
            .to([self.account.relay.as_str()])
            .await?;
        if out.success.is_empty() {
            return Err(Error::NotDelivered(format!("{:?}", out.failed)));
        }
        if let Ok(mut peers) = self.peers.lock() {
            peers.remove(&self.account.pubkey); // next `peer` reads the new profile
        }
        Ok(())
    }

    /// My display name (`display_name`, spec § 3): free, not unique, always shown
    /// with my handle. Empty removes it.
    pub async fn set_display_name(&self, name: &str) -> Result<()> {
        let name = display_name(name);
        self.edit_profile(|p| p.display_name = name).await
    }

    async fn publish_relay_lists(
        &self,
        account: &Account,
        also: &[&str],
        profile: Option<Event>,
    ) -> Result<()> {
        let relay = account.relay.as_str();
        let lists = [
            event::build(&self.keys, Kind::RelayList, [Tag::parse(["r", relay])?], "")?,
            event::build(
                &self.keys,
                Kind::InboxRelays,
                [Tag::parse(["relay", relay])?],
                "",
            )?,
        ];
        for ev in profile.iter().chain(&lists) {
            let out = self
                .client
                .send_event(ev)
                .to(std::iter::once(relay).chain(also.iter().copied()))
                .await?;
            if out.success.is_empty() {
                return Err(Error::NotDelivered(format!("{:?}", out.failed)));
            }
        }
        Ok(())
    }

    /// At each start: my 10050 must name my relay, or contacts can't write to
    /// me (after a device link, a key import, an older version).
    async fn check_relay_lists(&self) -> Result<()> {
        let relay = self.account.relay.as_str();
        let mine = Filter::new()
            .author(self.account.pubkey)
            .kind(Kind::InboxRelays)
            .limit(1);
        let events = self
            .client
            .fetch_events(ReqTarget::single(relay, [mine]))
            .timeout(TIMEOUT)
            .await?;
        if events.first().is_some_and(|ev| relay_tags(ev) == [relay]) {
            return Ok(());
        }
        self.publish_relay_lists(&self.account, &[], None).await
    }

    pub fn account(&self) -> &Account {
        &self.account
    }

    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }

    /// The secret key encrypted with `password` (NIP-49, `ncryptsec`): a backup
    /// that's useless to whoever finds it without the password.
    pub fn export_key_encrypted(&self, password: &str) -> Result<String> {
        if password.chars().count() < MIN_PASSWORD {
            return Err(Error::Invalid(format!(
                "a password has {MIN_PASSWORD} characters at least"
            )));
        }
        Identity::from_nsec(&self.export_key())?.to_ncryptsec(password)
    }

    /// The secret key (`nsec`), for a backup or a device link.
    pub fn export_key(&self) -> String {
        match self.keys.secret_key().to_bech32() {
            Ok(nsec) => nsec,
            Err(never) => match never {},
        }
    }

    /// Forgets the account on this device: keychain entry, account file and
    /// local history. Without another device or a backup, the account is lost.
    pub async fn logout(&self) -> Result<()> {
        // Best effort: an instance that's down shouldn't keep me logged in.
        drop(self.push_unregister().await);
        self.close().await;
        Identity::delete(&self.account.handle)?;
        forget_local(&self.dir)
    }

    /// Looks up `pseudo@instance` and remembers the result.
    pub async fn search(&self, handle: &str) -> Result<Peer> {
        let found = resolve(handle).await?;
        // Through `peer`, so the profile (name, picture) comes with it and a
        // name already known isn't dropped from the cache.
        self.hint_handle(found.pubkey, found.handle.as_deref().unwrap_or(handle));
        let peer = self.peer(found.pubkey).await;
        if peer.handle.is_some() {
            return Ok(peer);
        }
        let peer = self.vouched(found);
        self.remember(peer.clone());
        Ok(peer)
    }

    /// What to show for a key: its verified handle, else just the npub. The
    /// handle comes from its profile (kind 0) or from its messages (`nip05`
    /// tag), and counts only if it resolves back to the key (NIP-05).
    pub async fn peer(&self, pubkey: PublicKey) -> Peer {
        if let Some(peer) = self.cached(&pubkey) {
            return self.vouched(peer);
        }
        let filter = Filter::new().author(pubkey).kind(Kind::Metadata).limit(1);
        let profile = self
            .client
            .fetch_events(filter)
            .timeout(TIMEOUT)
            .await
            .ok()
            .and_then(|events| Metadata::from_json(&events.first()?.content).ok());
        let hint = self.hints.lock().ok().and_then(|h| h.get(&pubkey).cloned());
        let claims = profile
            .as_ref()
            .and_then(|p| p.nip05.clone())
            .into_iter()
            .chain(hint);
        let mut peer = unverified(pubkey);
        for handle in claims {
            if let Ok(found) = resolve(&handle).await
                && found.pubkey == pubkey
            {
                peer = found;
                break;
            }
        }
        // Not in my pool (another instance): their profile is on their relays.
        let profile = match profile {
            Some(p) => Some(p),
            None if !peer.relays.is_empty() => {
                for relay in &peer.relays {
                    drop(self.client.add_relay(relay.as_str()).await);
                    drop(self.client.connect_relay(relay.as_str()).await);
                }
                let filter = Filter::new().author(pubkey).kind(Kind::Metadata).limit(1);
                let ask = peer
                    .relays
                    .iter()
                    .map(|r| (r.as_str(), vec![filter.clone()]));
                let events = self
                    .client
                    .fetch_events(ReqTarget::manual(ask))
                    .timeout(TIMEOUT);
                events
                    .await
                    .ok()
                    .and_then(|e| Metadata::from_json(&e.first()?.content).ok())
            }
            None => None,
        };
        peer.display_name = profile
            .as_ref()
            .and_then(|p| p.display_name.as_deref())
            .and_then(display_name);
        peer.about = profile
            .as_ref()
            .and_then(|p| p.about.as_deref())
            .and_then(crate::profile::about);
        if let (Some(domain), Some(profile)) = (
            peer.handle.as_deref().and_then(crate::block::domain),
            profile,
        ) {
            let hosts = [domain];
            let on_theirs = |url: &String| media::allowed(url, &hosts).is_some();
            peer.style = crate::profile::Style::read(&profile).clean(&hosts);
            peer.picture = profile.picture.filter(on_theirs);
            peer.banner = profile.banner.filter(on_theirs);
        }
        let peer = self.vouched(peer);
        self.remember(peer.clone());
        peer
    }

    /// Notes the handle a sender claims; a key shown unverified gets looked up again.
    fn hint(&self, message: &Message) {
        if let Some(handle) = &message.nip05 {
            self.hint_handle(message.sender, handle);
        }
    }

    /// `sender` claims `handle`: checked at the next lookup.
    pub(crate) fn hint_handle(&self, sender: PublicKey, handle: &str) {
        let Ok(mut hints) = self.hints.lock() else {
            return;
        };
        if sender == self.account.pubkey
            || hints.insert(sender, handle.to_owned()).as_deref() == Some(handle)
        {
            return;
        }
        if let Ok(mut peers) = self.peers.lock()
            && peers.get(&sender).is_some_and(|p| p.handle.is_none())
        {
            peers.remove(&sender);
        }
    }

    /// Sends `text` to `to`, one person or a group's members (NIP-17), and
    /// returns the message as stored.
    pub async fn send_dm(&self, to: &[PublicKey], text: &str) -> Result<Message> {
        self.reply_dm(to, text, None).await
    }

    /// Same, answering message `reply` (spec § 5, Répondre).
    pub async fn reply_dm(
        &self,
        to: &[PublicKey],
        text: &str,
        reply: Option<nostr::prelude::EventId>,
    ) -> Result<Message> {
        let mut tags: Vec<Tag> = reply.into_iter().map(Tag::event).collect();
        if let Some(preview) = crate::preview::fetch(text).await {
            tags.push(preview.to_tag()?);
        }
        let sent = self
            .deliver(dm::wrap_with(
                &self.keys,
                &self.dm_tags(to).await?,
                to,
                text,
                tags,
            )?)
            .await?;
        Ok(self.with_reply(sent).await)
    }

    /// `message` with whom it replies to, which only the whole conversation tells.
    async fn with_reply(&self, message: Message) -> Message {
        if message.reply.is_none() {
            return message;
        }
        let id = message.id;
        self.messages_all()
            .await
            .ok()
            .and_then(|all| all.into_iter().find(|m| m.id == id))
            .unwrap_or(message)
    }

    /// Sets the disappearing-messages timer of the conversation with `to`, in
    /// seconds, 0 to stop (spec § 5, Messages éphémères).
    pub async fn set_dm_timer(&self, to: &[PublicKey], ttl: u64) -> Result<Message> {
        self.deliver(dm::wrap_timer(&self.keys, &self.author_tags()?, to, ttl)?)
            .await
    }

    /// The conversation's timer: its latest `9018`, if any.
    pub async fn dm_timer(&self, to: &[PublicKey]) -> Result<u64> {
        let messages = self.messages(to).await?;
        Ok(messages.iter().rev().find_map(|m| m.timer).unwrap_or(0))
    }

    /// Who wrote it, and when it disappears if the conversation has a timer.
    async fn dm_tags(&self, to: &[PublicKey]) -> Result<Vec<Tag>> {
        let mut tags = self.author_tags()?;
        let ttl = self.dm_timer(to).await?;
        if ttl > 0 {
            let at = Timestamp::now() + Duration::from_secs(ttl);
            tags.push(Tag::expiration(at));
        }
        Ok(tags)
    }

    /// Replaces the text of my message `id` in the conversation with `to`
    /// (spec § 5), and returns it as it now reads.
    pub async fn edit_dm(
        &self,
        to: &[PublicKey],
        id: nostr::prelude::EventId,
        text: &str,
    ) -> Result<Message> {
        let room = dm::room(self.keys.public_key(), to);
        let mine = self.messages_all().await?.into_iter().any(|m| {
            m.id == id && m.sender == self.account.pubkey && m.room == room && m.editable()
        });
        if !mine {
            return Err(Error::Invalid("not my message".into()));
        }
        self.deliver(dm::wrap_edit(
            &self.keys,
            &self.dm_tags(to).await?,
            to,
            id,
            text,
        )?)
        .await?;
        self.messages_all()
            .await?
            .into_iter()
            .find(|m| m.id == id)
            .ok_or(Error::NotDelivered("edit".into()))
    }

    /// Adds or removes my `emoji` on message `id` of the conversation with `to` (spec § 5).
    pub async fn react_dm(
        &self,
        to: &[PublicKey],
        id: nostr::prelude::EventId,
        emoji: &str,
        on: bool,
    ) -> Result<()> {
        let (room, me) = (dm::room(self.keys.public_key(), to), self.account.pubkey);
        if on {
            let shown = self.messages_all().await?.into_iter().any(|m| {
                m.id == id
                    && m.room == room
                    && !m.reactions.iter().any(|r| r.mine && r.emoji == emoji)
            });
            if shown {
                let tags = self.dm_tags(to).await?;
                self.deliver(dm::wrap_reaction(&self.keys, &tags, to, id, emoji)?)
                    .await?;
            }
            return Ok(());
        }
        let mine: Vec<_> = self
            .opened_all()
            .await?
            .into_values()
            .filter(|m| m.react == Some(id) && m.sender == me && m.room == room && m.text == emoji)
            .collect();
        for r in mine {
            self.deliver(dm::wrap_delete(&self.keys, &self.author_tags()?, to, r.id)?)
                .await?;
        }
        Ok(())
    }

    /// Deletes my message `id` of the conversation with `to` (spec § 5).
    pub async fn delete_dm(&self, to: &[PublicKey], id: nostr::prelude::EventId) -> Result<()> {
        let room = dm::room(self.keys.public_key(), to);
        let mine = self
            .messages_all()
            .await?
            .into_iter()
            .any(|m| m.id == id && m.sender == self.account.pubkey && m.room == room);
        if !mine {
            return Err(Error::Invalid("not my message".into()));
        }
        self.deliver(dm::wrap_delete(&self.keys, &self.author_tags()?, to, id)?)
            .await
            .map(drop)
    }

    /// Names a group, or renames it (spec § 5). Creating a group is naming it.
    pub async fn name_group(&self, to: &[PublicKey], subject: &str) -> Result<Message> {
        self.deliver(dm::wrap_subject(
            &self.keys,
            &self.author_tags()?,
            to,
            subject,
        )?)
        .await
    }

    /// Encrypts and uploads a file, then sends it to `to` (NIP-17 kind 15).
    pub async fn send_dm_file(
        &self,
        to: &[PublicKey],
        bytes: &[u8],
        mime: &str,
        name: &str,
    ) -> Result<Message> {
        let file = self.upload_attachment(bytes, mime, name).await?;
        self.deliver(dm::wrap_file(
            &self.keys,
            &self.dm_tags(to).await?,
            to,
            &file,
        )?)
        .await
    }

    /// Sets my profile picture (public, uploaded to my instance).
    pub async fn set_profile_picture(&self, bytes: Vec<u8>, mime: &str) -> Result<()> {
        let url = media::upload(&self.keys, &self.account.relay, bytes, mime).await?;
        let url = Url::parse(&url).map_err(|e| Error::Invalid(e.to_string()))?;
        self.edit_profile(|p| p.picture = Some(url.to_string()))
            .await
    }

    /// The decrypted file. Without `explicit` (a click), only from my instance
    /// and my communities' instances (spec § 10), else `NotAllowed`.
    pub async fn open_attachment(&self, file: &Attachment, explicit: bool) -> Result<Vec<u8>> {
        if !explicit && media::allowed(&file.url, &self.trusted_hosts().await?).is_none() {
            return Err(Error::NotAllowed);
        }
        let cipher = self.cached_download(&file.url, &file.sha256).await?;
        media::decrypt(file, &cipher)
    }

    /// A community or profile picture, from a trusted host only.
    pub async fn picture(&self, url: &str) -> Result<Vec<u8>> {
        let hash = media::allowed(url, &self.trusted_hosts().await?).ok_or(Error::NotAllowed)?;
        self.cached_download(url, &hash).await
    }

    pub(crate) async fn upload_attachment(
        &self,
        bytes: &[u8],
        mime: &str,
        name: &str,
    ) -> Result<Attachment> {
        if bytes.len() > media::MAX_SIZE {
            return Err(Error::TooLarge);
        }
        let (cipher, mut file) = media::encrypt(bytes, mime, name)?;
        file.url = media::upload(
            &self.keys,
            &self.account.relay,
            cipher,
            "application/octet-stream",
        )
        .await?;
        Ok(file)
    }

    /// My instance and the instances of my communities.
    async fn trusted_hosts(&self) -> Result<Vec<String>> {
        let mut hosts: Vec<String> = self.communities_relays().await?;
        hosts.push(self.account.relay.clone());
        Ok(hosts.iter().filter_map(|r| media::host(r)).collect())
    }

    /// Blobs are cached as downloaded: ciphertext for attachments.
    async fn cached_download(&self, url: &str, sha256: &str) -> Result<Vec<u8>> {
        let path = self.dir.join(MEDIA_DIR).join(sha256);
        if let Ok(bytes) = std::fs::read(&path)
            && media::sha256_hex(&bytes) == sha256
        {
            return Ok(bytes);
        }
        let bytes = media::download(url, sha256).await?;
        std::fs::create_dir_all(self.dir.join(MEDIA_DIR))?;
        std::fs::write(&path, &bytes)?;
        Ok(bytes)
    }

    /// Each member's gift wrap to their relays, then my copy to mine. The copy
    /// goes out if anyone got the message; then an error names who didn't.
    // ponytail: one member after the other (≤ 9). Send in parallel if it gets slow.
    pub(crate) async fn deliver(&self, wraps: dm::Wraps) -> Result<Message> {
        // In MLS when everyone can (spec § 15); a room that can't be made: NIP-17.
        // A room I'm out of stays read-only, or this would make it anew.
        if self.gone_rooms().await?.contains(&wraps.room) {
            return Err(Error::NotInGroup);
        }
        if let Ok(Some(room)) = self.room_for(&wraps.room).await {
            return self.send_in_room(&room, wraps.rumor).await;
        }
        if wraps.room.len() > dm::MAX_ROOM {
            return Err(Error::Invalid(format!(
                "past {} members, everyone needs MLS (spec § 15)",
                dm::MAX_ROOM
            )));
        }
        let mut failed = Vec::new();
        for (to, gift) in &wraps.members {
            if let Err(e) = self.send_to_inbox(*to, gift).await {
                failed.push(e.to_string());
            }
        }
        if failed.len() == wraps.members.len() {
            return Err(Error::NotDelivered(failed.join("; ")));
        }
        self.client
            .send_event(&wraps.to_self)
            .to([self.account.relay.as_str()])
            .await?;
        if !failed.is_empty() {
            return Err(Error::NotDelivered(failed.join("; ")));
        }
        dm::unwrap(&self.keys, &wraps.to_self)
    }

    pub(crate) async fn send_to_inbox(&self, to: PublicKey, gift: &Event) -> Result<()> {
        let relays = self.inbox(to).await?;
        let out = self
            .client
            .send_event(gift)
            .to(relays.iter().map(String::as_str))
            .await?;
        if out.success.is_empty() {
            return Err(Error::NotDelivered(format!("{:?}", out.failed)));
        }
        Ok(())
    }

    /// Where `to` gets DMs (spec federation § 3): its 10050, read on the relays
    /// of its instance (NIP-05) and the ones it last listed (kept in my
    /// database). Without a 10050, its instance's relays. Connected on return.
    async fn inbox(&self, to: PublicKey) -> Result<Vec<String>> {
        if let Some(relays) = self.inboxes.lock().ok().and_then(|i| i.get(&to).cloned()) {
            return Ok(relays);
        }
        let mut peer = self.peer(to).await;
        if peer.handle.is_none() {
            // Not seen since I started: their messages may name them (`hint`).
            drop(self.messages_all().await);
            peer = self.peer(to).await;
        }
        let listed = Filter::new().author(to).kind(Kind::InboxRelays).limit(1);
        let db = self.client.database();
        let known = db
            .query(listed.clone())
            .await?
            .first()
            .map(relay_tags)
            .unwrap_or_default();
        let mut candidates: Vec<String> = peer
            .relays
            .iter()
            .map(|r| r.to_string())
            .chain(known)
            .collect();
        candidates.sort();
        candidates.dedup();
        for relay in &candidates {
            self.client.add_relay(relay.as_str()).await?;
            self.client.connect_relay(relay.as_str()).await?;
        }
        if !candidates.is_empty() {
            let ask = candidates
                .iter()
                .map(|r| (r.as_str(), vec![listed.clone()]));
            // Saved in my database: the newest list wins, even when a relay is down later.
            drop(
                self.client
                    .fetch_events(ReqTarget::manual(ask))
                    .timeout(TIMEOUT)
                    .await,
            );
        }
        let mut relays = db
            .query(listed)
            .await?
            .first()
            .map(relay_tags)
            .unwrap_or_default();
        if relays.is_empty() {
            relays = peer.relays.iter().map(|r| r.to_string()).collect();
        }
        if relays.is_empty() {
            return Err(Error::NotDelivered(format!(
                "{}: no relay known for this contact",
                peer.npub
            )));
        }
        for relay in &relays {
            self.client.add_relay(relay.as_str()).await?;
            self.client.connect_relay(relay.as_str()).await?;
        }
        if let Ok(mut inboxes) = self.inboxes.lock() {
            inboxes.insert(to, relays.clone());
        }
        Ok(relays)
    }

    /// Conversations, most recent first. Requests (rooms where I never wrote) included.
    pub async fn conversations(&self) -> Result<Vec<Conversation>> {
        let mut all = group(self.messages_all().await?, self.account.pubkey);
        let gone = self.gone_rooms().await?;
        for c in &mut all {
            c.left = gone.contains(&c.room);
            if let Some(room) = self.known_room(&c.room) {
                (c.id, c.owner) = (Some(room.id), Some(room.owner));
            }
        }
        Ok(all)
    }

    /// Messages of the conversation with `members` (me added), oldest first.
    pub async fn messages(&self, members: &[PublicKey]) -> Result<Vec<Message>> {
        let room = dm::room(self.keys.public_key(), members);
        let mut all = self.messages_all().await?;
        all.retain(|m| m.room == room);
        Ok(all)
    }

    // ponytail: decrypts the whole history on every call. Cache the plaintext
    // (encrypted at rest) when it gets slow. Order is per second (NIP-01
    // `created_at`): same-second messages fall back to id order.
    pub(crate) async fn messages_all(&self) -> Result<Vec<Message>> {
        let mut by_id = self.opened_all().await?;
        let blocks = self.blocks().await?;
        let mut all = Vec::with_capacity(by_id.len());
        // Authors of what replies point to, deleted ones included.
        let authors: HashMap<_, _> = by_id.iter().map(|(id, m)| (*id, m.sender)).collect();
        // My message or reaction, gone with what targets it (spec § 5, supprimer).
        let deletes: Vec<Message> = by_id
            .values()
            .filter(|m| m.delete.is_some())
            .cloned()
            .collect();
        for d in deletes {
            if let Some(id) = d.delete
                && by_id
                    .get(&id)
                    .is_some_and(|m| m.sender == d.sender && m.room == d.room)
            {
                by_id.remove(&id);
            }
        }
        by_id.retain(|_, m| m.delete.is_none());
        let mut reactions: Vec<Message> = by_id
            .values()
            .filter(|m| m.react.is_some())
            .cloned()
            .collect();
        by_id.retain(|_, m| m.react.is_none());
        reactions.sort_by_key(|r| (r.created_at, r.id));
        let mut counted = std::collections::HashSet::new();
        for r in reactions {
            let Some(m) = r.react.and_then(|id| by_id.get_mut(&id)) else {
                continue;
            };
            if m.room != r.room
                || m.edit.is_some()
                || self.hidden(r.sender, &blocks).await
                || !counted.insert((m.id, r.sender, r.text.clone()))
            {
                continue;
            }
            let mine = r.sender == self.account.pubkey;
            match m.reactions.iter_mut().find(|x| x.emoji == r.text) {
                Some(x) => {
                    x.count += 1;
                    x.mine |= mine;
                }
                None => m.reactions.push(crate::community::Reaction {
                    emoji: r.text,
                    count: 1,
                    mine,
                }),
            }
        }
        for m in by_id.values_mut() {
            m.reply_to = m.reply.and_then(|id| {
                Some(crate::community::ReplyTo {
                    id,
                    author: *authors.get(&id)?,
                })
            });
        }
        let edits: Vec<Message> = by_id
            .values()
            .filter(|m| m.edit.is_some())
            .cloned()
            .collect();
        by_id.retain(|_, m| m.edit.is_none());
        // The newest edit by the author wins (spec § 5, Modifier un message).
        for e in edits {
            if let Some(m) = e.edit.and_then(|id| by_id.get_mut(&id))
                && m.sender == e.sender
                && m.room == e.room
                && m.editable()
                && m.edited.is_none_or(|at| at <= e.created_at)
            {
                m.text = e.text;
                m.edited = Some(e.created_at);
                m.preview = m.preview.take().filter(|p| p.shows(&m.text));
            }
        }
        for m in by_id.into_values() {
            self.hint(&m);
            if !self.hidden(m.sender, &blocks).await {
                all.push(m);
            }
        }
        all.sort_by_key(|m| m.created_at);
        Ok(all)
    }

    /// Every DM rumor I can open, reactions, deletions and edits included.
    async fn opened_all(&self) -> Result<BTreeMap<nostr::prelude::EventId, Message>> {
        let filter = Filter::new()
            .kind(Kind::GiftWrap)
            .pubkey(self.keys.public_key());
        let events = self.client.database().query(filter).await?;
        // Expired: gone from here too (spec § 5, Messages éphémères).
        let now = Timestamp::now();
        let mut expired = Vec::new();
        let opened: Vec<Message> = events
            .iter()
            .filter_map(|ev| {
                let m = dm::unwrap(&self.keys, ev).ok()?;
                if m.expires_at.is_some_and(|at| at <= now) {
                    expired.push(ev.id);
                    return None;
                }
                Some(m)
            })
            .collect();
        if !expired.is_empty() {
            self.client
                .database()
                .delete(Filter::new().ids(expired))
                .await?;
        }
        Ok(opened
            .into_iter()
            .chain(self.kept_messages().await?)
            .map(|m| (m.id, m))
            .collect())
    }

    /// Calls `on_update` for each new DM, channel message, community change,
    /// incoming call or voice change, until the session closes.
    pub async fn listen(&self, on_update: impl Fn(Update)) {
        let mut notifications = self.client.notifications();
        let mut local = self.updates.subscribe();
        let mut relay = self
            .client
            .monitor()
            .cloned()
            .unwrap_or_else(|| Monitor::new(1))
            .subscribe();
        let mine = RelayUrl::parse(&self.account.relay).ok();
        // Welcomes that came in while no one listened (spec § 15).
        drop(self.sync_rooms().await);
        let mut presence = tokio::time::interval(Duration::from_secs(crate::presence::TICK_SECS));
        loop {
            let notification = tokio::select! {
                n = notifications.next() => match n {
                    Some(n) => n,
                    None => return,
                },
                Ok(update) = local.recv() => {
                    on_update(update);
                    continue;
                }
                Ok(MonitorNotification::StatusChanged { relay_url, status }) = relay.recv() => {
                    if Some(relay_url) == mine {
                        match status {
                            RelayStatus::Connected => on_update(Update::Relay { online: true }),
                            RelayStatus::Disconnected | RelayStatus::Terminated | RelayStatus::Sleeping => {
                                on_update(Update::Relay { online: false })
                            }
                            _ => {}
                        }
                    }
                    continue;
                }
                // ponytail: blocks the loop up to TIMEOUT when a relay is slow;
                // spawn it if messages lag behind.
                _ = presence.tick() => {
                    if let Ok(online) = self.presence_tick().await {
                        on_update(Update::Presence { online });
                    }
                    continue;
                }
            };
            let ClientNotification::Event {
                event,
                subscription_id,
                ..
            } = notification
            else {
                continue;
            };
            // A room I follow (spec § 15): its messages, its changes. Whatever
            // the subscription: a catch-up's may be the one that sees it first.
            if self.follows_room(&event) {
                for message in self.room_event(&event).await.unwrap_or_default() {
                    self.on_dm(message, &on_update).await;
                }
                if [crate::room::ROOM, Kind::GroupLeaveRequest].contains(&event.kind) {
                    on_update(Update::Rooms);
                }
                continue;
            }
            // A 9011 fetched by a catch-up is opened there, in order with the commits.
            if event.kind == crate::mls::MESSAGE
                && !subscription_id.as_str().starts_with("community:")
            {
                continue;
            }
            if [crate::typing::TYPING, crate::typing::EPHEMERAL_WRAP].contains(&event.kind) {
                if let Some(update) = self.typing_update(&event).await {
                    on_update(update);
                }
                continue;
            }
            if event.kind == Kind::GiftWrap {
                match dm::unwrap(&self.keys, &event) {
                    Ok(message) => self.on_dm(message, &on_update).await,
                    // Not a message: a receipt (spec § 5), a welcome into a room,
                    // a wake (spec § 15).
                    Err(_) if let Some(update) = self.read_update(&event) => on_update(update),
                    Err(_) => {
                        for message in self.welcomed(&event).await.unwrap_or_default() {
                            self.on_dm(message, &on_update).await;
                        }
                    }
                }
            } else if event.kind == crate::presence::PRESENCE {
                if let Some(online) = self.presence_event(&event) {
                    on_update(Update::Presence { online });
                }
            } else if let Some(update) = self.community_update(&event).await {
                on_update(update);
            }
        }
    }

    /// A DM that came in: notified, unless hidden; a request doesn't ring.
    /// An edit sends the message it edits, as it now reads.
    async fn on_dm(&self, message: Message, on_update: &impl Fn(Update)) {
        // A reaction or a deletion: the conversation reads differently.
        if message.react.is_some() || message.delete.is_some() {
            on_update(Update::Rooms);
            return;
        }
        if let Some(id) = message.edit {
            if let Ok(all) = self.messages_all().await
                && let Some(message) = all.into_iter().find(|m| m.id == id)
            {
                on_update(Update::Dm {
                    message,
                    request: false,
                });
            }
            return;
        }
        self.hint(&message);
        let message = self.with_reply(message).await;
        let blocks = self.blocks().await.unwrap_or_default();
        if self.hidden(message.sender, &blocks).await {
            return;
        }
        // Someone new wrote to me, or their presence key changed.
        if message
            .presence
            .as_ref()
            .is_some_and(|(key, _)| self.new_presence_key(key))
        {
            drop(self.follow_presence(true).await);
        }
        // A request (I never wrote there) doesn't ring nor notify.
        let request = message.sender != self.account.pubkey
            && self.messages_all().await.is_ok_and(|all| {
                !all.iter()
                    .any(|m| m.room == message.room && m.sender == self.account.pubkey)
            });
        let ring = !request
            && dm::rings(&message, self.account.pubkey, Timestamp::now())
            && self.invited_by_member_instance(&message).await;
        #[cfg(feature = "voice")]
        if let Some(call) = message.call.as_ref().filter(|c| c.ended)
            && message.sender != self.account.pubkey
        {
            drop(self.call_ended(&call.id).await);
        }
        on_update(Update::Dm {
            message: message.clone(),
            request,
        });
        if ring {
            let until = message.created_at + dm::RING_SECS;
            on_update(Update::Ring { message, until });
        }
    }

    /// A call invite must point at its sender's instance (domain of their
    /// verified handle), so no one can make me contact a server of their choice.
    pub(crate) async fn invited_by_member_instance(&self, message: &Message) -> bool {
        let Some(invite) = message.call.as_ref().and_then(|c| c.invite.as_ref()) else {
            return false;
        };
        // The sender's first: the usual case, one lookup.
        let mut room = message.room.clone();
        room.sort_by_key(|pk| *pk != message.sender);
        self.member_instances(&room).await.contains(&invite.url)
    }

    /// The instances of `room`'s members, in its order (mine where I am), each
    /// once; a handle that doesn't verify gives none (spec § 11).
    pub(crate) async fn member_instances(&self, room: &[PublicKey]) -> Vec<String> {
        let mut out = Vec::new();
        for pk in room {
            let handle = if *pk == self.account.pubkey {
                Some(self.account.handle.clone())
            } else {
                self.peer(*pk).await.handle
            };
            if let Some(url) = handle.as_deref().and_then(instance_url)
                && !out.contains(&url)
            {
                out.push(url);
            }
        }
        out
    }

    /// A NIP-98 signed request, built by hand: rust-nostr's HttpMethod has no DELETE.
    pub(crate) async fn nip98(
        &self,
        method: reqwest::Method,
        url: &str,
        body: String,
    ) -> Result<reqwest::Response> {
        let auth = event::build(
            &self.keys,
            Kind::HttpAuth,
            [
                Tag::parse(["u", url])?,
                Tag::parse(["method", method.as_str()])?,
                Tag::parse(["payload", &hex::encode(Sha256::digest(&body))])?,
            ],
            "",
        )?;
        let auth = base64::Engine::encode(
            &base64::engine::general_purpose::STANDARD,
            serde_json::to_string(&auth)?,
        );
        Ok(http()
            .request(method, url)
            .header("Authorization", format!("Nostr {auth}"))
            .header("Content-Type", "application/json")
            .body(body)
            .send()
            .await?)
    }

    pub async fn close(&self) {
        #[cfg(feature = "voice")]
        drop(self.leave_voice().await);
        self.client.shutdown().await;
    }

    fn cached(&self, pubkey: &PublicKey) -> Option<Peer> {
        self.peers.lock().ok()?.get(pubkey).cloned()
    }

    fn remember(&self, peer: Peer) {
        if let Ok(mut peers) = self.peers.lock() {
            peers.insert(peer.pubkey, peer);
        }
    }
}

/// Pages back through `filter` with `until`: the relay caps each answer (100
/// events for khatru's SQLite store). Stops on a page with nothing new.
// ponytail: more than a page of events in the same second would loop on that
// second; gift wrap timestamps are randomized (NIP-59), so it doesn't happen.
// Plain closure returning a future, not `AsyncFn`: keeps callers `Send` (Tauri).
pub(crate) async fn backfill<Fut>(filter: Filter, fetch: impl Fn(Filter) -> Fut) -> Result<usize>
where
    Fut: Future<Output = Result<Vec<Event>>>,
{
    let mut seen = std::collections::HashSet::new();
    let mut until = Timestamp::now();
    loop {
        let page = fetch(filter.clone().until(until)).await?;
        let Some(oldest) = page.iter().map(|e| e.created_at).min() else {
            return Ok(seen.len());
        };
        let before = seen.len();
        seen.extend(page.iter().map(|e| e.id));
        if seen.len() == before {
            return Ok(seen.len());
        }
        until = oldest;
    }
}

/// Resolves `pseudo@instance` through the instance directory (NIP-05).
pub async fn resolve(handle: &str) -> Result<Peer> {
    let handle = handle.trim().trim_start_matches('@').to_lowercase();
    let (url, address) = nip05_lookup(&handle)?;
    let json = http()
        .get(url)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    let profile = Nip05Profile::from_raw_json(&address, &json).map_err(|_| Error::NotFound)?;
    Ok(Peer {
        handle: Some(handle),
        npub: npub(&profile.public_key),
        pubkey: profile.public_key,
        picture: None,
        display_name: None,
        about: None,
        banner: None,
        style: crate::profile::Style::default(),
        verified: false,
        key_changed: false,
        relays: profile.relays,
    })
}

/// The local database, encrypted (SQLite3 Multiple Ciphers, ChaCha20-Poly1305)
/// with a key derived from my secret key, like `mls.bin`. One from before is
/// encrypted in place first.
/// Deletes this device's local state: account file, history, MLS, push,
/// trust and media.
fn forget_local(dir: &Path) -> Result<()> {
    for file in [
        ACCOUNT_FILE,
        EVENTS_DB,
        "events.db-wal",
        "events.db-shm",
        crate::push::PUSH_FILE,
        crate::mls::FILE,
        crate::trust::FILE,
    ] {
        match std::fs::remove_file(dir.join(file)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    match std::fs::remove_dir_all(dir.join(MEDIA_DIR)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
        _ => {}
    }
    Ok(())
}

/// Before signing in as `pubkey`: state left by another account (its key lost
/// without a logout) is encrypted with that key and would fail to open.
fn forget_others(dir: &Path, pubkey: &PublicKey) -> Result<()> {
    let mine = std::fs::read(dir.join(ACCOUNT_FILE))
        .ok()
        .and_then(|raw| serde_json::from_slice::<Account>(&raw).ok())
        .is_some_and(|a| a.pubkey == *pubkey);
    match mine {
        true => Ok(()),
        false => forget_local(dir),
    }
}

async fn open_db(dir: &Path, keys: &Keys) -> Result<NostrSqlite> {
    let key = hex::encode(
        Sha256::new()
            .chain_update(b"chaton-db-v0")
            .chain_update(keys.secret_key().as_secret_bytes())
            .finalize(),
    );
    let path = dir.join(EVENTS_DB);
    encrypt_in_place(&path, &key)?;
    // The key goes in the URI: nostr-sqlite has no hook to run `PRAGMA key`
    // on its connection.
    let mut uri = nostr::prelude::Url::from_file_path(&path)
        .map_err(|()| Error::Invalid("local database path".into()))?;
    uri.set_query(Some(&key_param(&key)));
    Ok(NostrSqlite::builder().in_file(uri.as_str()).build().await?)
}

/// The URI parameters that open the database with `key` (hex).
fn key_param(key: &str) -> String {
    format!("cipher=chacha20&hexkey={key}")
}

/// Encrypts the plain SQLite database at `path` with `key` (hex), if it is
/// one; else does nothing. `rekey` rewrites it in one transaction, out of WAL.
fn encrypt_in_place(path: &Path, key: &str) -> Result<()> {
    use std::io::Read;
    let mut header = [0u8; 16];
    let plain = std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut header))
        .is_ok_and(|()| &header == b"SQLite format 3\0");
    if !plain {
        return Ok(()); // none yet, or already encrypted
    }
    let conn = rusqlite::Connection::open(path)?;
    conn.query_row("PRAGMA journal_mode = DELETE", [], |_| Ok(()))?;
    conn.pragma_update(None, "cipher", "chacha20")?;
    conn.pragma_update(None, "hexrekey", key)?;
    conn.close().map_err(|(_, e)| e)?;
    Ok(())
}

/// Where to look `handle` up, and its address to read the answer. NIP-05 is
/// HTTPS on a bare domain (checked by `Nip05Address`); a local dev instance
/// is plain HTTP with a port, so its host is checked here.
fn nip05_lookup(handle: &str) -> Result<(String, Nip05Address)> {
    if let Some((name, host)) = handle.split_once('@')
        && is_dev_host(host)
    {
        let address = Nip05Address::parse(&format!("{name}@localhost"))?;
        let url = format!(
            "http://{host}/.well-known/nostr.json?name={}",
            address.name()
        );
        return Ok((url, address));
    }
    let address = Nip05Address::parse(handle)?;
    Ok((address.url().to_string(), address))
}

/// `localhost` or `127.0.0.1`, maybe with a port, and nothing else.
fn is_dev_host(host: &str) -> bool {
    let (name, port) = host.split_once(':').unwrap_or((host, "1"));
    matches!(name, "localhost" | "127.0.0.1")
        && !port.is_empty()
        && port.bytes().all(|b| b.is_ascii_digit())
}

/// Last message per peer, most recent conversation first. `messages` is sorted oldest first.
/// One conversation per room. `messages` oldest first: the latest name wins.
fn group(messages: Vec<Message>, me: PublicKey) -> Vec<Conversation> {
    let mut rooms: HashMap<Vec<PublicKey>, Conversation> = HashMap::new();
    for m in messages {
        let c = rooms.entry(m.room.clone()).or_insert_with(|| Conversation {
            room: m.room.clone(),
            id: None,
            owner: None,
            left: false,
            subject: None,
            last: m.clone(),
            request: true,
        });
        c.request &= m.sender != me;
        if m.subject.is_some() {
            c.subject.clone_from(&m.subject);
        }
        c.last = m;
    }
    let mut conversations: Vec<Conversation> = rooms.into_values().collect();
    conversations.sort_by_key(|c| std::cmp::Reverse(c.last.created_at));
    conversations
}

/// The relays of a 10050 (`relay` tags) or a 10002 (`r` tags).
fn relay_tags(ev: &Event) -> Vec<String> {
    ev.tags
        .iter()
        .filter_map(|t| match t.as_slice() {
            [k, url, ..] if k == "relay" || k == "r" => Some(url.trim_end_matches('/').to_string()),
            _ => None,
        })
        .collect()
}

fn host(url: &Url) -> Result<String> {
    let host = url
        .host_str()
        .ok_or_else(|| Error::Invalid("instance URL has no host".into()))?;
    Ok(match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_string(),
    })
}

fn unverified(pubkey: PublicKey) -> Peer {
    Peer {
        handle: None,
        npub: npub(&pubkey),
        pubkey,
        picture: None,
        display_name: None,
        about: None,
        banner: None,
        style: crate::profile::Style::default(),
        verified: false,
        key_changed: false,
        relays: Vec::new(),
    }
}

/// Longest display name, in characters.
pub const MAX_DISPLAY_NAME: usize = 32;

/// A display name as shown: one line, trimmed, `MAX_DISPLAY_NAME` characters at
/// most, `None` when empty.
pub(crate) fn display_name(raw: &str) -> Option<String> {
    let one_line: String = raw
        .chars()
        .map(|c| if crate::profile::hidden(c) { ' ' } else { c })
        .collect();
    let name: String = one_line
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_DISPLAY_NAME)
        .collect();
    (!name.is_empty()).then_some(name)
}

/// A profile event, always after `last` (replaceable: same second = lowest id wins).
fn profile_event(keys: &Keys, profile: &Metadata, last: Option<Timestamp>) -> Result<Event> {
    let at = last.map_or(Timestamp::now(), |t| Timestamp::now().max(t + 1));
    Ok(event::builder(Kind::Metadata, [], &profile.as_json())?
        .custom_created_at(at)
        .finalize(keys)?)
}

fn npub(pubkey: &PublicKey) -> String {
    match pubkey.to_bech32() {
        Ok(npub) => npub,
        Err(never) => match never {},
    }
}

/// The base URL of the instance of `pseudo@instance`: `https://instance`,
/// plain HTTP for a local dev instance.
pub(crate) fn instance_url(handle: &str) -> Option<String> {
    let domain = handle.split_once('@')?.1;
    let scheme = if is_local_host(domain) {
        "http"
    } else {
        "https"
    };
    Some(format!("{scheme}://{domain}"))
}

/// `localhost` or `127.0.0.1`, with or without a port: plain HTTP/WS allowed (dev).
pub(crate) fn is_local_host(host: &str) -> bool {
    matches!(host.split(':').next(), Some("localhost" | "127.0.0.1"))
}

pub(crate) fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(TIMEOUT)
        .build()
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn opens_at_once_with_the_relay_down() {
        keyring_core::set_default_store(keyring_core::mock::Store::new().unwrap());
        let dir = std::env::temp_dir().join(format!("chaton-offline-{}", Timestamp::now()));
        let identity = Identity::generate();
        identity.save("me@down.example").unwrap();
        let account = Account {
            handle: "me@down.example".into(),
            relay: "ws://127.0.0.1:9".into(),
            pubkey: identity.public_key(),
            npub: identity.npub(),
        };
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(ACCOUNT_FILE),
            serde_json::to_vec(&account).unwrap(),
        )
        .unwrap();
        let session = tokio::time::timeout(Duration::from_secs(3), Session::open(&dir))
            .await
            .expect("open waits for the relay")
            .unwrap()
            .expect("account");
        assert!(!session.relay_online().await);
        session.close().await;
        drop(std::fs::remove_dir_all(dir));
    }

    #[test]
    fn a_new_account_forgets_another_ones_state() {
        let dir = std::env::temp_dir().join(format!("chaton-others-{}", Timestamp::now()));
        std::fs::create_dir_all(&dir).unwrap();
        let account = |keys: &Keys| Account {
            handle: "me@a.example".into(),
            relay: "ws://a.example".into(),
            pubkey: keys.public_key(),
            npub: String::new(),
        };
        let (old, new) = (Keys::generate(), Keys::generate());
        let leave = |owner: &Keys| {
            std::fs::write(
                dir.join(ACCOUNT_FILE),
                serde_json::to_vec(&account(owner)).unwrap(),
            )
            .unwrap();
            std::fs::write(dir.join(EVENTS_DB), b"history").unwrap();
        };
        leave(&new);
        forget_others(&dir, &new.public_key()).unwrap();
        assert!(dir.join(EVENTS_DB).exists(), "my own history stays");
        leave(&old);
        forget_others(&dir, &new.public_key()).unwrap();
        assert!(!dir.join(EVENTS_DB).exists());
        assert!(!dir.join(ACCOUNT_FILE).exists());
        drop(std::fs::remove_dir_all(dir));
    }

    #[test]
    fn groups_conversations_by_room_latest_first() {
        let (me, bob, carol) = (Keys::generate(), Keys::generate(), Keys::generate());
        let (pk_me, pk_bob, pk_carol) = (me.public_key(), bob.public_key(), carol.public_key());
        // My copy of what I send, my wrap of what bob sends.
        let mine = |wraps: dm::Wraps| dm::unwrap(&me, &wraps.to_self).unwrap();
        let from_bob = |wraps: dm::Wraps| {
            let (_, gift) = wraps
                .members
                .into_iter()
                .find(|(pk, _)| *pk == pk_me)
                .unwrap();
            dm::unwrap(&me, &gift).unwrap()
        };
        let mut msgs = vec![
            from_bob(dm::wrap(&bob, &[], &[pk_me], "1 from bob").unwrap()),
            mine(dm::wrap_subject(&me, &[], &[pk_bob, pk_carol], "Projet").unwrap()),
            mine(dm::wrap(&me, &[], &[pk_carol], "3 to carol").unwrap()),
            from_bob(dm::wrap(&bob, &[], &[pk_me, pk_carol], "4 in the group").unwrap()),
            mine(dm::wrap(&me, &[], &[pk_bob], "5 to bob").unwrap()),
        ];
        for (i, m) in msgs.iter_mut().enumerate() {
            m.created_at = Timestamp::from_secs(100 + i as u64);
        }

        let convs = group(msgs, pk_me);
        let rooms: Vec<_> = convs
            .iter()
            .map(|c| (c.room.len(), c.last.text.as_str()))
            .collect();
        // The 1:1 with bob and the group with bob stay apart.
        assert_eq!(
            rooms,
            [(2, "5 to bob"), (3, "4 in the group"), (2, "3 to carol")]
        );
        assert_eq!(convs[1].subject.as_deref(), Some("Projet"));
        assert_eq!(convs[0].room, dm::room(pk_me, &[pk_bob]));
        assert_eq!(convs[0].subject, None);
        assert!(!convs[0].request && !convs[1].request);
        // Bob alone in a room: a request until I answer.
        let alone = from_bob(dm::wrap(&bob, &[], &[pk_me], "hello?").unwrap());
        assert!(group(vec![alone.clone()], pk_me)[0].request);
        let answer = mine(dm::wrap(&me, &[], &[pk_bob], "hi").unwrap());
        assert!(!group(vec![alone, answer], pk_me)[0].request);
    }

    #[tokio::test]
    async fn backfill_pages_past_the_relay_cap() {
        let keys = Keys::generate();
        let all: Vec<Event> = (0..250)
            .map(|i| {
                nostr_sdk::prelude::EventBuilder::new(Kind::TextNote, i.to_string())
                    .custom_created_at(Timestamp::from_secs(1_000 + i / 2)) // 2 per second
                    .finalize(&keys)
                    .unwrap()
            })
            .collect();
        // A relay that answers newest first, at most 100 events.
        let fetch = |f: Filter| {
            let until = f.until.unwrap();
            let mut page: Vec<Event> = all
                .iter()
                .filter(|e| e.created_at <= until)
                .cloned()
                .collect();
            page.sort_by_key(|e| std::cmp::Reverse(e.created_at));
            page.truncate(100);
            std::future::ready(Ok(page))
        };
        assert_eq!(backfill(Filter::new(), fetch).await.unwrap(), 250);
    }

    #[test]
    fn display_names_are_one_short_line() {
        assert_eq!(
            display_name("  Léa\n🐱\u{202e}  ").as_deref(),
            Some("Léa 🐱")
        );
        assert_eq!(display_name(" \t ").as_deref(), None);
        assert_eq!(
            display_name(&"x".repeat(50)).unwrap().chars().count(),
            MAX_DISPLAY_NAME
        );
    }

    #[test]
    fn a_plain_database_is_encrypted_in_place() {
        let dir = std::env::temp_dir().join(format!(
            "chaton-db-{}",
            Keys::generate().public_key().to_hex()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(EVENTS_DB);
        let key = "2dd29ca851e7b56e4697b0e1f08507293d761a05ce4d1b628663f411a8086d99";
        let plain = rusqlite::Connection::open(&path).unwrap();
        plain
            .execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES ('secret-marker');")
            .unwrap();
        drop(plain);

        encrypt_in_place(&path, key).unwrap();
        let raw = std::fs::read(&path).unwrap();
        assert!(!raw.starts_with(b"SQLite format 3"));
        assert!(!raw.windows(13).any(|w| w == b"secret-marker"));
        let read = |uri: &str| {
            rusqlite::Connection::open(uri)
                .and_then(|c| c.query_row("SELECT x FROM t", [], |r| r.get::<_, String>(0)))
        };
        let uri = format!("file:{}?{}", path.display(), key_param(key));
        assert_eq!(read(&uri).unwrap(), "secret-marker");
        assert!(read(path.to_str().unwrap()).is_err());

        // Already encrypted: left alone.
        encrypt_in_place(&path, key).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), raw);
    }

    #[test]
    fn nip05_url_plain_http_only_for_localhost() {
        let url = |h: &str| nip05_lookup(h).map(|(url, _)| url);
        assert_eq!(
            url("bob@localhost:8099").unwrap(),
            "http://localhost:8099/.well-known/nostr.json?name=bob"
        );
        assert_eq!(
            url("bob@chaton.example").unwrap(),
            "https://chaton.example/.well-known/nostr.json?name=bob"
        );
        assert!(
            url("bob@localhost.evil.example")
                .unwrap()
                .starts_with("https://")
        );
        assert!(url("bob@localhost:80/x?name=eve").is_err());
        assert!(url("bob&name=eve@localhost:8099").is_err());
        assert!(url("bob@evil.example:8099").is_err());
    }
}
