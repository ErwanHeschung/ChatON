//! DMs in MLS (spec protocol § 15): one room per conversation, hosted by its
//! creator's relay, which orders its commits; NIP-17 with whoever has no key
//! package. Each opened rumor is kept in my local database: it opens once.

use std::collections::{HashMap, HashSet};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use nostr::nips::nip59::{GiftWrapBuilder, UnwrappedGift};
use nostr_sdk::prelude::{
    Event, Filter, FinalizeEvent, FinalizeUnsignedEvent, Kind, PublicKey, ReqTarget,
    SingleLetterTag, SubscriptionId, Tag, Timestamp, UnsignedEvent,
};
use openmls::prelude::MlsGroup;

use crate::community::{host_of, random_id, tag_values};
use crate::dm::{self, Message};
use crate::media::{self, Attachment};
use crate::mls::{self, Audience, Mls, Opened};
use crate::session::{Session, TIMEOUT};
use crate::{Error, Result, event};

/// A room's members, signed by its owner.
pub(crate) const ROOM: Kind = Kind::Custom(9014);
/// A welcome into a room (a rumor, in a gift wrap).
pub(crate) const WELCOME: Kind = Kind::Custom(444);
/// Wakes a member up for their push notification (a rumor, in a gift wrap).
pub(crate) const WAKE: Kind = Kind::Custom(9015);
/// Its owner took me out of a room (a rumor, in a gift wrap).
pub(crate) const REMOVED: Kind = Kind::Custom(9016);
/// A rumor I opened in a room, kept in my local database: never published.
pub(crate) const OPENED: Kind = Kind::Custom(4444);
/// A room I'm out of, read-only from now on: local, never published.
const GONE: Kind = Kind::Custom(4445);
/// Rumor and envelope time may differ this much (spec § 15, Messages).
const SKEW_SECS: u64 = 600;
/// How far back a room's live subscription starts.
const LIVE_SLACK_SECS: u64 = 60;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Room {
    pub id: String,
    pub relay: String,
    pub owner: PublicKey,
    /// Sorted, me included.
    pub members: Vec<PublicKey>,
    /// Its list's time: of two rooms of the same people, the oldest one wins.
    pub at: Timestamp,
    /// How many its list names, before departures: more than 2, a group.
    pub listed: usize,
}

/// A room I know of: from a welcome sent to me (or to myself, for my other devices).
struct Known {
    relay: String,
    owner: PublicKey,
    welcome: Option<(Vec<u8>, Timestamp)>,
}

/// The rumor `o` carries, if it may be shown in `room` (spec § 15, Messages):
/// a 14, 15 or 9018 by the MLS sender, who wrote the envelope. Its `p` tags may be an
/// older list: it shows under the room's members now.
pub(crate) fn rumor_in(o: &Opened, room: &Room) -> Option<UnsignedEvent> {
    let mut rumor: UnsignedEvent = serde_json::from_slice(&o.plain).ok()?;
    rumor.id = None; // computed, never taken as sent
    let k = tag_values(&o.envelope, "k").next()?;
    let skew = o
        .envelope
        .created_at
        .as_secs()
        .abs_diff(rumor.created_at.as_secs());
    let ok = o.group == room.id
        && rumor.pubkey == o.sender
        && o.envelope.pubkey == o.sender
        && [
            Kind::PrivateDirectMessage,
            dm::FILE_MESSAGE,
            dm::TIMER,
            Kind::Reaction,
            Kind::EventDeletion,
        ]
        .contains(&rumor.kind)
        && rumor.kind.as_u16().to_string() == k
        && skew <= SKEW_SECS;
    ok.then_some(rumor)
}

/// What a room's live subscription follows.
const ROOM_KINDS: [Kind; 5] = [
    mls::MESSAGE,
    mls::COMMIT,
    mls::GROUP_INFO,
    ROOM,
    Kind::GroupLeaveRequest,
];

/// My marker that `room` is over for me.
fn gone(me: PublicKey, room: &str) -> Filter {
    Filter::new()
        .author(me)
        .kind(GONE)
        .custom_tag(SingleLetterTag::LOWERCASE_H, room)
}

fn subscription(room: &str) -> SubscriptionId {
    SubscriptionId::new(format!("room:{room}"))
}

impl Session {
    /// This device's key package, on my relay (spec § 15), new at each start.
    pub(crate) async fn publish_key_package(&self) -> Result<()> {
        let (device, kp) = {
            let mut mls = self.mls()?;
            (mls.device(), mls.key_package()?)
        };
        let tags = [
            Tag::identifier(device),
            Tag::parse(["mls_protocol_version", "1.0"])?,
            Tag::parse(["mls_ciphersuite", "0x0001"])?,
        ];
        let ev = event::build(&self.keys, mls::KEY_PACKAGE, tags, &B64.encode(kp))?;
        self.client
            .send_event(&ev)
            .to([self.account().relay.as_str()])
            .await?;
        Ok(())
    }

    /// The key packages of `who`'s devices, from the relays of their handle.
    async fn key_packages(&self, who: PublicKey) -> Vec<openmls::prelude::KeyPackage> {
        let relays: Vec<String> = if who == self.account().pubkey {
            vec![self.account().relay.clone()]
        } else {
            let peer = self.peer(who).await;
            peer.relays.iter().map(|r| r.to_string()).collect()
        };
        for relay in &relays {
            drop(self.client.add_relay(relay.as_str()).await);
            drop(self.client.connect_relay(relay.as_str()).await);
        }
        let filter = Filter::new().author(who).kind(mls::KEY_PACKAGE);
        let ask = relays.iter().map(|r| (r.as_str(), vec![filter.clone()]));
        let Ok(events) = self
            .client
            .fetch_events(ReqTarget::manual(ask))
            .timeout(TIMEOUT)
            .await
        else {
            return Vec::new();
        };
        events.iter().filter_map(mls::key_package_of).collect()
    }

    /// The room to write to `members` (me included) in: a known one, or a new
    /// one if all the others have a key package. `None`: NIP-17.
    pub(crate) async fn room_for(&self, members: &[PublicKey]) -> Result<Option<Room>> {
        if let Some(room) = self.known_room(members) {
            return Ok(Some(room));
        }
        let me = self.account().pubkey;
        for pk in members.iter().copied().filter(|pk| *pk != me) {
            let without = self
                .no_key_package
                .lock()
                .map_err(|_| poisoned())?
                .contains(&pk);
            if without {
                return Ok(None);
            }
            if self.key_packages(pk).await.is_empty() {
                // ponytail: remembered until the app restarts.
                self.no_key_package
                    .lock()
                    .map_err(|_| poisoned())?
                    .insert(pk);
                return Ok(None);
            }
        }
        self.create_room(members).await.map(Some)
    }

    pub(crate) fn known_room(&self, members: &[PublicKey]) -> Option<Room> {
        let rooms = self.rooms.lock().ok()?;
        rooms
            .values()
            .filter(|r| r.members == members)
            .min_by_key(|r| (r.at, r.id.clone()))
            .cloned()
    }

    /// A new room on my relay: its list, its group with everyone's devices in
    /// it, and a welcome to each of us.
    async fn create_room(&self, members: &[PublicKey]) -> Result<Room> {
        let relay = self.account().relay.clone();
        let id = random_id()?;
        let tags = members.iter().map(|pk| Tag::public_key(*pk));
        let list = self.group_event(&relay, ROOM, &id, tags, "").await?;
        let room = Room {
            id,
            relay,
            owner: self.account().pubkey,
            members: members.to_vec(),
            at: list.created_at,
            listed: members.len(),
        };
        self.follow_room(&room).await?;
        self.sync_room(&room, None, Vec::new(), true).await?;
        Ok(room)
    }

    /// Keeps `room` and follows it live; or, if it's over for me, lets it go
    /// (spec § 15, Fin d'un salon pour moi). Whether it's followed.
    async fn follow_room(&self, room: &Room) -> Result<bool> {
        let me = self.account().pubkey;
        // A group down to two by departures would pass for their 1:1.
        if !room.members.contains(&me) || (room.listed > 2 && room.members.len() < 3) {
            self.mark_gone(&room.id).await?;
            return Ok(false);
        }
        self.client.database().delete(gone(me, &room.id)).await?;
        self.rooms
            .lock()
            .map_err(|_| poisoned())?
            .insert(room.id.clone(), room.clone());
        let filter = Filter::new()
            .kinds(ROOM_KINDS)
            .custom_tag(SingleLetterTag::LOWERCASE_H, &room.id)
            // An event signed just before, stored just after: not lost between
            // this and the catch-up. Read twice, it doesn't open twice.
            .since(Timestamp::now() - LIVE_SLACK_SECS);
        self.resubscribe(subscription(&room.id), &room.relay, vec![filter])
            .await?;
        Ok(true)
    }

    /// `id` is over for me: no more following it, its group forgotten, its
    /// conversation read-only. Once.
    async fn mark_gone(&self, id: &str) -> Result<()> {
        self.rooms.lock().map_err(|_| poisoned())?.remove(id);
        drop(self.client.unsubscribe(&subscription(id)).await);
        self.mls()?.forget(id)?;
        let me = self.account().pubkey;
        if self.client.database().count(gone(me, id)).await? > 0 {
            return Ok(());
        }
        let marker = event::build(&self.keys, GONE, [Tag::parse(["h", id])?], "")?;
        self.client.database().save_event(&marker).await?;
        drop(self.updates.send(crate::community::Update::Rooms));
        Ok(())
    }

    /// The conversations of the rooms I'm out of: the members of the last
    /// message I kept in each.
    pub(crate) async fn gone_rooms(&self) -> Result<Vec<Vec<PublicKey>>> {
        let me = self.account().pubkey;
        let db = self.client.database();
        let mut rooms = Vec::new();
        for marker in db.query(Filter::new().author(me).kind(GONE)).await?.iter() {
            let Some(id) = tag_values(marker, "h").next() else {
                continue;
            };
            let last = Filter::new()
                .author(me)
                .kind(OPENED)
                .custom_tag(SingleLetterTag::LOWERCASE_H, id)
                .limit(1);
            let kept = db.query(last).await?;
            let Some(rumor) = kept
                .first()
                .and_then(|ev| serde_json::from_str::<UnsignedEvent>(&ev.content).ok())
            else {
                continue;
            };
            let named: Vec<PublicKey> = rumor.tags.public_keys().collect();
            rooms.push(dm::room(rumor.pubkey, &named));
        }
        Ok(rooms)
    }

    /// Leaves the group `room` (me included): a 9022, then it's over for me.
    pub async fn leave_room(&self, room: &[PublicKey]) -> Result<()> {
        let me = self.account().pubkey;
        let r = self
            .known_room(&dm::room(me, room))
            .filter(|r| r.listed > 2)
            .ok_or_else(|| Error::Invalid("not a group in MLS".into()))?;
        self.group_event(&r.relay, Kind::GroupLeaveRequest, &r.id, Vec::new(), "")
            .await?;
        self.mark_gone(&r.id).await
    }

    /// Brings my group of `room` in line (spec § 13, Suivre les membres), opening
    /// `pending` on the way. `add`: as its owner, also add the devices missing.
    async fn sync_room(
        &self,
        room: &Room,
        welcome: Option<(Vec<u8>, Timestamp)>,
        mut pending: Vec<Event>,
        add: bool,
    ) -> Result<Vec<Opened>> {
        let _one_at_a_time = self.mls_sync.lock().await;
        let me = self.account().pubkey;
        let mut opened = Vec::new();
        let audience = Audience {
            group: room.id.clone(),
            members: room.members.iter().copied().collect(),
            starters: HashSet::from([room.owner]),
            welcome,
        };
        if !audience.members.contains(&me) {
            self.mls()?.forget(&room.id)?;
            return Ok(opened);
        }
        for _ in 0..mls::ROUNDS {
            if !self
                .sync_group(&room.relay, &audience, &mut pending, &mut opened)
                .await?
            {
                continue;
            }
            if !add || room.owner != me || self.add_devices(room).await? {
                break;
            }
        }
        Ok(opened)
    }

    /// As the owner: adds every device of the room's people that has a key
    /// package and isn't in the group, and welcomes them. `true`: nothing to add.
    async fn add_devices(&self, room: &Room) -> Result<bool> {
        let Some(mut g) = self.mls()?.load(&room.id)?.filter(MlsGroup::is_active) else {
            return Ok(true);
        };
        let present = Mls::devices(&g);
        let mut devices = Vec::new();
        for pk in &room.members {
            devices.extend(
                self.key_packages(*pk)
                    .await
                    .into_iter()
                    .filter(|kp| !present.contains(&mls::device_key(kp))),
            );
        }
        if devices.is_empty() {
            return Ok(true);
        }
        let added: HashSet<PublicKey> = devices
            .iter()
            .filter_map(|kp| mls::owner_of(kp).ok())
            .collect();
        let at = g.epoch().as_u64();
        let (commit, welcome) = self.mls()?.add(&mut g, &devices)?;
        let mut tags = vec![Tag::parse(["epoch", &at.to_string()])?];
        for pk in &added {
            tags.push(Tag::parse(["add", &pk.to_hex()])?);
        }
        let sent = self
            .group_event(
                &room.relay,
                mls::COMMIT,
                &room.id,
                tags,
                &B64.encode(commit),
            )
            .await;
        self.mls()?.settle(&mut g, sent.is_ok())?;
        if let Err(e) = sent {
            return mls::lost_race(e).map(|_| false);
        }
        self.publish_info(&room.relay, &room.id).await?;
        // To each one added, all their devices in it; mine learn of the room.
        let me = self.account().pubkey;
        let tags = [
            Tag::parse(["h", &room.id])?,
            Tag::parse(["relay", &room.relay])?,
            // Who I am, to check the room is on my instance (§ 5).
            Tag::parse(["nip05", &self.account().handle])?,
        ];
        let rumor = event::builder(WELCOME, tags, &B64.encode(welcome))?.finalize_unsigned(me);
        for pk in added.iter().chain([&me]) {
            let gift = GiftWrapBuilder::new(*pk, rumor.clone()).finalize(&self.keys)?;
            let sent = match *pk == me {
                true => self
                    .client
                    .send_event(&gift)
                    .to([self.account().relay.as_str()])
                    .await
                    .map(drop)
                    .map_err(Error::from),
                false => self.send_to_inbox(*pk, &gift).await,
            };
            drop(sent); // ponytail: who missed it enters on their own later
        }
        Ok(false)
    }

    /// `rumor` in `room`, kept here, and a wake to the others (spec § 15).
    pub(crate) async fn send_in_room(&self, room: &Room, rumor: UnsignedEvent) -> Result<Message> {
        let json = serde_json::to_string(&rumor)?;
        let sealed = self.seal_room(room, json.as_bytes()).await?;
        let mut tags = vec![Tag::parse(["k", &rumor.kind.as_u16().to_string()])?];
        // Its relay forgets it when it disappears (spec § 5, Messages éphémères).
        if let Some(at) = rumor.tags.expiration() {
            tags.push(Tag::expiration(at));
        }
        self.group_event(
            &room.relay,
            mls::MESSAGE,
            &room.id,
            tags,
            &B64.encode(sealed),
        )
        .await?;
        let me = self.account().pubkey;
        let kept = event::build(&self.keys, OPENED, [Tag::parse(["h", &room.id])?], &json)?;
        self.client.database().save_event(&kept).await?;
        let wake = event::builder(WAKE, [Tag::parse(["h", &room.id])?], "")?.finalize_unsigned(me);
        for pk in room.members.iter().filter(|pk| **pk != me) {
            let gift = GiftWrapBuilder::new(*pk, wake.clone()).finalize(&self.keys)?;
            // ponytail: one after the other (up to 49), spawn them if it drags.
            drop(self.send_to_inbox(*pk, &gift).await);
        }
        dm::read(me, me, rumor, dm::MAX_MLS_ROOM)
    }

    async fn seal_room(&self, room: &Room, plain: &[u8]) -> Result<Vec<u8>> {
        {
            let _one_at_a_time = self.mls_sync.lock().await;
            match self.mls()?.seal(&room.id, plain) {
                Err(Error::NotFound) => {}
                done => return done,
            }
        }
        self.sync_room(room, None, Vec::new(), false).await?;
        let _one_at_a_time = self.mls_sync.lock().await;
        match self.mls()?.seal(&room.id, plain) {
            Err(Error::NotFound) => Err(Error::NotDelivered(
                "restricted: not in this room's group".into(),
            )),
            done => done,
        }
    }

    /// Keeps the rumors of `opened` that may be shown, as messages.
    async fn keep(&self, room: &Room, opened: Vec<Opened>) -> Vec<Message> {
        let me = self.account().pubkey;
        let mut out = Vec::new();
        for o in &opened {
            let Some(rumor) = rumor_in(o, room) else {
                continue;
            };
            let Ok(json) = serde_json::to_string(&rumor) else {
                continue;
            };
            let kept = Tag::parse(["h", &room.id])
                .map_err(Error::from)
                .and_then(|h| event::build(&self.keys, OPENED, [h], &json));
            let Ok(kept) = kept else {
                continue;
            };
            if self.client.database().save_event(&kept).await.is_err() {
                continue;
            }
            if let Ok(mut m) = dm::read(me, rumor.pubkey, rumor, dm::MAX_MLS_ROOM) {
                m.room.clone_from(&room.members);
                out.push(m);
            }
        }
        out
    }

    /// The rumors I kept, as messages (spec § 15, Garder).
    pub(crate) async fn kept_messages(&self) -> Result<Vec<Message>> {
        let me = self.account().pubkey;
        let filter = Filter::new().author(me).kind(OPENED);
        let events = self.client.database().query(filter).await?;
        let now = Timestamp::now();
        let mut expired = Vec::new();
        let kept = {
            let rooms = self.rooms.lock().map_err(|_| poisoned())?;
            events
                .iter()
                .filter_map(|ev| {
                    let mut rumor: UnsignedEvent = serde_json::from_str(&ev.content).ok()?;
                    rumor.id = None;
                    let mut m = dm::read(me, rumor.pubkey, rumor, dm::MAX_MLS_ROOM).ok()?;
                    // Gone from here too (spec § 5, Messages éphémères).
                    if m.expires_at.is_some_and(|at| at <= now) {
                        expired.push(ev.id);
                        return None;
                    }
                    // Under its room's people now; a room I left: as it was then.
                    let room = tag_values(ev, "h").next().and_then(|id| rooms.get(id));
                    if let Some(room) = room {
                        m.room.clone_from(&room.members);
                    }
                    Some(m)
                })
                .collect::<Vec<_>>()
        };
        if !expired.is_empty() {
            self.client
                .database()
                .delete(Filter::new().ids(expired))
                .await?;
        }
        Ok(kept)
    }

    /// For a device I link (spec § 8, Historique des MP): my markers, then my
    /// kept rumors newest first, up to a file's size; uploaded encrypted.
    /// `None`: nothing to hand over.
    pub(crate) async fn upload_history(&self) -> Result<Option<Attachment>> {
        let me = self.account().pubkey;
        let db = self.client.database();
        let gone = db.query(Filter::new().author(me).kind(GONE)).await?;
        let kept = db.query(Filter::new().author(me).kind(OPENED)).await?;
        if kept.is_empty() {
            return Ok(None);
        }
        let (mut items, mut size) = (Vec::new(), 2);
        for ev in gone.iter().chain(kept.iter()) {
            let json = serde_json::to_string(ev)?;
            size += json.len() + 1;
            if size > media::MAX_SIZE {
                break; // ponytail: older messages past 25 MB stay behind
            }
            items.push(json);
        }
        let plain = format!("[{}]", items.join(","));
        let (cipher, mut history) = media::encrypt(plain.as_bytes(), "application/json", "")?;
        let relay = &self.account().relay;
        history.url = media::upload(&self.keys, relay, cipher, "application/octet-stream").await?;
        Ok(Some(history))
    }

    /// On a device just linked: takes `history` from my instance, keeps what
    /// is mine and of the right kinds, then deletes the file.
    pub(crate) async fn import_history(&self, history: &Attachment) -> Result<()> {
        let relay = media::host(&self.account().relay).unwrap_or_default();
        let hash = media::allowed(&history.url, &[relay])
            .filter(|h| *h == history.sha256)
            .ok_or_else(|| Error::Invalid("history not on my instance".into()))?;
        let plain = media::decrypt(history, &media::download(&history.url, &hash).await?)?;
        let me = self.account().pubkey;
        let db = self.client.database();
        for ev in serde_json::from_slice::<Vec<Event>>(&plain)? {
            if ev.pubkey == me && [OPENED, GONE].contains(&ev.kind) && ev.verify().is_ok() {
                db.save_event(&ev).await?;
            }
        }
        media::delete(&self.keys, &history.url, &hash).await
    }

    /// Rooms from the welcomes in my gift wraps (to me, or from my own devices).
    async fn known_rooms(&self) -> Result<HashMap<String, Known>> {
        let me = self.account().pubkey;
        let filter = Filter::new().kind(Kind::GiftWrap).pubkey(me);
        let events = self.client.database().query(filter).await?;
        let blocks = self.blocks().await?;
        let mut known: HashMap<String, Known> = HashMap::new();
        let mut removed = Vec::new();
        for ev in events.iter() {
            let Ok(UnwrappedGift { sender, rumor }) = UnwrappedGift::from_gift_wrap(&self.keys, ev)
            else {
                continue;
            };
            let tag = |name| {
                rumor.tags.iter().find_map(|t| match t.as_slice() {
                    [k, v, ..] if k == name => Some(v.clone()),
                    _ => None,
                })
            };
            if rumor.kind == REMOVED && rumor.pubkey == sender {
                removed.extend(tag("h").map(|id| (id, sender, rumor.created_at)));
                continue;
            }
            let (Some(id), Some(relay)) = (tag("h"), tag("relay")) else {
                continue;
            };
            if rumor.kind != WELCOME
                || rumor.pubkey != sender
                || self.hidden(sender, &blocks).await
                || known
                    .get(&id)
                    .and_then(|k| k.welcome.as_ref())
                    .is_some_and(|(_, at)| *at >= rumor.created_at)
            {
                continue;
            }
            if let Some(handle) = tag("nip05") {
                self.hint_handle(sender, &handle);
            }
            // The room is on its creator's instance: no other server to reach.
            if sender != me && !self.hosted_by(sender, &relay).await {
                continue;
            }
            let welcome = B64.decode(&rumor.content).ok();
            known.insert(
                id,
                Known {
                    relay,
                    owner: sender,
                    welcome: welcome.map(|w| (w, rumor.created_at)),
                },
            );
        }
        // Taken out by its owner after my last welcome (spec § 15): over for me.
        for (id, by, at) in removed {
            let after = known
                .get(&id)
                .is_some_and(|k| k.owner == by && k.welcome.as_ref().is_none_or(|(_, w)| *w < at));
            if after {
                known.remove(&id);
                self.mark_gone(&id).await?;
            }
        }
        Ok(known)
    }

    /// `relay` is the instance of `who`'s verified handle.
    async fn hosted_by(&self, who: PublicKey, relay: &str) -> bool {
        let handle = self.peer(who).await.handle;
        handle
            .as_deref()
            .and_then(|h| h.split_once('@'))
            .is_some_and(|(_, domain)| domain.eq_ignore_ascii_case(host_of(relay)))
    }

    /// Every room I know of: followed, in line, its messages opened and kept.
    pub(crate) async fn sync_rooms(&self) -> Result<Vec<Message>> {
        let mut all = Vec::new();
        for (id, known) in self.known_rooms().await? {
            // One room down doesn't keep the others back.
            if let Ok(messages) = self.catch_up_room(&id, known).await {
                all.extend(messages);
            }
        }
        Ok(all)
    }

    async fn catch_up_room(&self, id: &str, known: Known) -> Result<Vec<Message>> {
        let room = self.load_room(id, &known.relay, known.owner).await?;
        if !self.follow_room(&room).await? {
            return Ok(Vec::new());
        }
        // From a little before the last one I kept: the rest opened already.
        let last = Filter::new()
            .author(self.account().pubkey)
            .kind(OPENED)
            .custom_tag(SingleLetterTag::LOWERCASE_H, id)
            .limit(1);
        let mut filter = Filter::new()
            .kind(mls::MESSAGE)
            .custom_tag(SingleLetterTag::LOWERCASE_H, id);
        if let Some(ev) = self.client.database().query(last).await?.first() {
            filter = filter.since(ev.created_at - SKEW_SECS);
        }
        let pending = self
            .client
            .fetch_events(ReqTarget::single(&room.relay, [filter]))
            .timeout(TIMEOUT)
            .await?
            .into_iter()
            .collect();
        let opened = self.sync_room(&room, known.welcome, pending, false).await?;
        Ok(self.keep(&room, opened).await)
    }

    /// `id`'s list on its relay, signed by `owner`, minus who left since.
    async fn load_room(&self, id: &str, relay: &str, owner: PublicKey) -> Result<Room> {
        self.client.add_relay(relay).await?;
        self.client.connect_relay(relay).await?;
        let filter = Filter::new()
            .kinds([ROOM, Kind::GroupLeaveRequest])
            .custom_tag(SingleLetterTag::LOWERCASE_H, id);
        let events = self
            .client
            .fetch_events(ReqTarget::single(relay, [filter]))
            .timeout(TIMEOUT)
            .await?;
        let list = events
            .iter()
            .filter(|e| e.kind == ROOM && e.pubkey == owner)
            .max_by_key(|e| e.created_at)
            .ok_or(Error::NotFound)?;
        let left: Vec<PublicKey> = events
            .iter()
            .filter(|e| e.kind == Kind::GroupLeaveRequest && e.created_at >= list.created_at)
            .map(|e| e.pubkey)
            .collect();
        let named: Vec<PublicKey> = list.tags.public_keys().collect();
        let mut members = dm::room(owner, &named);
        members.retain(|pk| !left.contains(pk));
        Ok(Room {
            id: id.into(),
            relay: relay.into(),
            owner,
            listed: named.len().max(members.len()),
            members,
            at: list.created_at,
        })
    }

    /// `ev` is of a room I follow.
    pub(crate) fn follows_room(&self, ev: &Event) -> bool {
        ROOM_KINDS.contains(&ev.kind)
            && tag_values(ev, "h")
                .next()
                .is_some_and(|id| self.rooms.lock().is_ok_and(|r| r.contains_key(id)))
    }

    /// An event of a room I follow: the messages it brings, if any.
    pub(crate) async fn room_event(&self, ev: &Event) -> Result<Vec<Message>> {
        let id = tag_values(ev, "h").next().ok_or(Error::NotFound)?;
        let room = self
            .rooms
            .lock()
            .map_err(|_| poisoned())?
            .get(id)
            .cloned()
            .ok_or(Error::NotFound)?;
        if ev.kind == ROOM || ev.kind == Kind::GroupLeaveRequest {
            let room = self.load_room(id, &room.relay, room.owner).await?;
            if !self.follow_room(&room).await? {
                return Ok(Vec::new());
            }
            let opened = self.sync_room(&room, None, Vec::new(), true).await?;
            return Ok(self.keep(&room, opened).await);
        }
        let opened = if ev.kind == mls::MESSAGE {
            self.open_room_messages(&room, vec![ev.clone()]).await?
        } else if self.behind_me(&room, ev)? {
            // Replayed by the subscription's slack: applied already.
            return Ok(Vec::new());
        } else {
            self.sync_room(&room, None, Vec::new(), false).await?
        };
        Ok(self.keep(&room, opened).await)
    }

    /// A commit or group info of an epoch my group is past.
    fn behind_me(&self, room: &Room, ev: &Event) -> Result<bool> {
        let g = self.mls()?.load(&room.id)?.filter(MlsGroup::is_active);
        Ok(g.is_some_and(|g| mls::epoch(ev) < g.epoch().as_u64()))
    }

    /// Opens 9011s: with my group as it is (those opened already are dropped
    /// there), or once caught up.
    async fn open_room_messages(
        &self,
        room: &Room,
        mut pending: Vec<Event>,
    ) -> Result<Vec<Opened>> {
        let mut opened = Vec::new();
        {
            let _one_at_a_time = self.mls_sync.lock().await;
            let mut mls = self.mls()?;
            if let Some(mut g) = mls.load(&room.id)?.filter(MlsGroup::is_active) {
                mls.open_due(&mut g, &mut pending, &mut opened)?;
            }
        }
        if pending.is_empty() {
            return Ok(opened);
        }
        self.sync_room(room, None, pending, false).await
    }

    /// As the creator of the group `room` (me included, 3 or more), makes
    /// `members` its people (spec § 15, Ajouter quelqu'un): the new ones are
    /// welcomed in, the others taken out. Returns the conversation's new key.
    pub async fn set_room_members(
        &self,
        room: &[PublicKey],
        members: &[PublicKey],
    ) -> Result<Vec<PublicKey>> {
        let me = self.account().pubkey;
        let members = dm::room(me, members);
        let old = self
            .known_room(&dm::room(me, room))
            .filter(|r| r.owner == me && r.members.len() > 2)
            .ok_or_else(|| Error::Invalid("not a group I created in MLS".into()))?;
        // A 1:1 stays a 1:1 (§ 5): a group doesn't come down to two.
        if members.len() < 3 || members.len() > dm::MAX_MLS_ROOM {
            return Err(Error::Invalid(format!(
                "a group has 3 to {} members",
                dm::MAX_MLS_ROOM
            )));
        }
        for pk in members.iter().filter(|pk| !old.members.contains(pk)) {
            if self.key_packages(*pk).await.is_empty() {
                return Err(Error::Invalid(format!("{pk} has no MLS key package")));
            }
        }
        // The relay takes a list newer than the last one only, to the second.
        while Timestamp::now() <= old.at {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        let tags = members.iter().map(|pk| Tag::public_key(*pk));
        let list = self
            .group_event(&old.relay, ROOM, &old.id, tags, "")
            .await?;
        let room = Room {
            members: members.clone(),
            at: list.created_at,
            listed: members.len(),
            ..old.clone()
        };
        self.follow_room(&room).await?;
        self.sync_room(&room, None, Vec::new(), true).await?;
        drop(self.updates.send(crate::community::Update::Rooms));
        // They can't read the list that takes them out: told apart (spec § 15).
        let notice =
            event::builder(REMOVED, [Tag::parse(["h", &room.id])?], "")?.finalize_unsigned(me);
        for pk in old.members.iter().filter(|pk| !members.contains(pk)) {
            let gift = GiftWrapBuilder::new(*pk, notice.clone()).finalize(&self.keys)?;
            drop(self.send_to_inbox(*pk, &gift).await); // ponytail: not retried
        }
        Ok(members)
    }

    /// A gift wrap that isn't a message: a welcome brings a room in; a wake
    /// says a message is there, in case it didn't come live.
    pub(crate) async fn welcomed(&self, ev: &Event) -> Result<Vec<Message>> {
        let UnwrappedGift { sender, rumor } = UnwrappedGift::from_gift_wrap(&self.keys, ev)?;
        let id = rumor.tags.iter().find_map(|t| match t.as_slice() {
            [k, v, ..] if k == "h" => Some(v.clone()),
            _ => None,
        });
        let room = id.and_then(|id| self.rooms.lock().ok()?.get(&id).cloned());
        match room {
            Some(room) if rumor.kind == WAKE => self.woken(&room, rumor.created_at).await,
            Some(room) if rumor.kind == REMOVED && sender == room.owner => {
                self.mark_gone(&room.id).await.map(|()| Vec::new())
            }
            _ if [WELCOME, WAKE].contains(&rumor.kind) => self.sync_rooms().await,
            _ => Ok(Vec::new()),
        }
    }

    /// The messages of `room` from a little before `at`; those already opened
    /// don't open again.
    async fn woken(&self, room: &Room, at: Timestamp) -> Result<Vec<Message>> {
        let filter = Filter::new()
            .kind(mls::MESSAGE)
            .custom_tag(SingleLetterTag::LOWERCASE_H, &room.id)
            .since(at - LIVE_SLACK_SECS);
        let pending = self
            .client
            .fetch_events(ReqTarget::single(&room.relay, [filter]))
            .timeout(TIMEOUT)
            .await?
            .into_iter()
            .collect();
        let opened = self.open_room_messages(room, pending).await?;
        Ok(self.keep(room, opened).await)
    }
}

fn poisoned() -> Error {
    Error::Invalid("lock poisoned".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use nostr_sdk::prelude::Keys;

    #[test]
    fn a_rumor_needs_its_sender_its_kind_and_its_group() {
        let (alice, bob) = (Keys::generate(), Keys::generate());
        let room = Room {
            id: "r7m2k9p4x1qa".into(),
            relay: "wss://a.example".into(),
            owner: alice.public_key(),
            members: dm::room(alice.public_key(), &[bob.public_key()]),
            at: Timestamp::from_secs(1),
            listed: 2,
        };
        let rumor = |by: &Keys, kind: Kind, to: &[PublicKey]| {
            let tags = to.iter().map(|pk| Tag::public_key(*pk));
            event::builder(kind, tags, "salut")
                .unwrap()
                .finalize_unsigned(by.public_key())
        };
        let opened = |by: &Keys, sent: &Keys, k: &str, r: &UnsignedEvent| Opened {
            envelope: event::build(
                by,
                mls::MESSAGE,
                [
                    Tag::parse(["h", "r7m2k9p4x1qa"]).unwrap(),
                    Tag::parse(["k", k]).unwrap(),
                ],
                "",
            )
            .unwrap(),
            group: "r7m2k9p4x1qa".into(),
            sender: sent.public_key(),
            plain: serde_json::to_vec(r).unwrap(),
        };
        let hi = rumor(&bob, Kind::PrivateDirectMessage, &[alice.public_key()]);
        assert!(rumor_in(&opened(&bob, &bob, "14", &hi), &room).is_some());
        // Each rule broken: dropped.
        assert!(rumor_in(&opened(&alice, &bob, "14", &hi), &room).is_none());
        assert!(rumor_in(&opened(&bob, &alice, "14", &hi), &room).is_none());
        assert!(rumor_in(&opened(&bob, &bob, "15", &hi), &room).is_none());
        // A reaction passes (spec § 5); a kind the room doesn't carry doesn't.
        let reaction = rumor(&bob, Kind::Reaction, &[alice.public_key()]);
        assert!(rumor_in(&opened(&bob, &bob, "7", &reaction), &room).is_some());
        let note = rumor(&bob, Kind::TextNote, &[alice.public_key()]);
        assert!(rumor_in(&opened(&bob, &bob, "1", &note), &room).is_none());
        let mut late = hi.clone();
        late.created_at = late.created_at + SKEW_SECS + 1;
        late.id = None;
        assert!(rumor_in(&opened(&bob, &bob, "14", &late), &room).is_none());
        let mut other = opened(&bob, &bob, "14", &hi);
        other.group = "autre000000a".into();
        assert!(rumor_in(&other, &room).is_none());
    }
}
