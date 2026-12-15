//! Communities (NIP-29, spec protocol § 9): a community is a group hosted by an
//! instance's relay, its channels are child groups. The relay enforces the
//! permissions and signs each group's state (39000-39003) with its own key
//! (NIP-11 `self`): state signed by anyone else is ignored.
//!
//! Everything received is in the local store (nostr-sdk saves it): reads come
//! from there, `sync_community` fills it and keeps a live subscription.
//! Messages, reactions, deletions and pins travel encrypted in 9011s (spec
//! § 13): the event inside is checked here, as the relay can't, then stored.

use std::collections::{HashMap, HashSet};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use nostr_sdk::prelude::{
    Event, EventBuilder, EventId, Filter, FinalizeEvent, Kind, PublicKey, ReqTarget,
    SingleLetterTag, SubscriptionId, Tag, Timestamp, nip44,
};
use serde::{Deserialize, Serialize};

use crate::media::{self, Attachment};
use crate::meta;
use crate::mls::{self, Audience};
use crate::perms::{self, Override, Policy, Role};
use crate::reads::NotifyLevel;
use crate::session::{Session, TIMEOUT, backfill, http, is_local_host};
use crate::{Error, Result, event, link};

pub const ROLE_ADMIN: &str = "admin";
pub const ROLE_MODERATOR: &str = "moderator";

const STATE_KINDS: [Kind; 5] = [
    Kind::GroupMetadata,
    Kind::GroupAdmins,
    Kind::GroupMembers,
    Kind::GroupRoles,
    Kind::GroupLivekitParticipants,
];
/// ChatON's pins (spec § 9, Messages): the whole list, from a moderator.
const SET_PINS: Kind = Kind::Custom(9010);
/// What a channel's history holds: 9011s, and events in the clear from before (spec § 13).
const CHAT_KINDS: [Kind; 4] = [
    mls::MESSAGE,
    Kind::ChatMessage,
    Kind::GroupDeleteEvent,
    Kind::Reaction,
];
/// What a 9011 may carry (spec § 13, Messages).
const SEALED_KINDS: [Kind; 6] = [
    Kind::ChatMessage,
    Kind::Reaction,
    Kind::GroupDeleteEvent,
    SET_PINS,
    crate::poll::VOTE,
    crate::calendar::RSVP,
];
/// Between a 9011 and the event inside, at most.
const SEAL_SKEW_SECS: u64 = 600;
const MAX_PINS: usize = 50;
const MAX_REACTION: usize = 64;
const ID_LEN: usize = 12;
/// Lines of the audit log fetched at once.
// ponytail: the last 500 only; page with `until` if a community needs more history.
const AUDIT_LIMIT: usize = 500;
const INVITE_LEN: usize = 8;
/// Lowercase Crockford base32: a subset of the `[a-z0-9]` the spec allows for ids.
const ID_ALPHABET: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Community {
    pub id: String,
    pub relay: String,
    pub name: String,
    pub picture: Option<String>,
    pub about: Option<String>,
    pub banner: Option<String>,
    pub channels: Vec<Channel>,
    /// In display order; a channel names its own (spec § 9, Salons et catégories).
    pub categories: Vec<Category>,
    /// My role ids here, empty for a plain member.
    pub roles: Vec<String>,
    /// The owner (spec § 9), if the relay names one.
    pub owner: Option<PublicKey>,
    /// My permissions in the community (spec § 9), in spec order.
    pub perms: Vec<String>,
    /// Every role, highest first, `everyone` last.
    pub all_roles: Vec<Role>,
    /// The roles strictly below mine: those I may edit, move, delete and give.
    pub manageable_roles: Vec<String>,
    /// End of my timeout (unix seconds), 0: none (spec § 9, Modération).
    pub timeout: u64,
    /// What notifies me here (this device).
    pub notify: NotifyLevel,
    /// Its own emoji, valid and on its instance (spec § 9, Emojis de la communauté).
    pub emoji: Vec<Emoji>,
    /// Its rules, shown before writing (spec § 9, Règles de la communauté).
    pub rules: Option<String>,
    /// Whether its current rules (if any) were accepted on this device.
    pub rules_accepted: bool,
    /// Its automod list, a word or phrase per line (spec § 9, Automodération).
    pub automod: Option<String>,
    /// Shown in its instance's directory (spec § 9, Annuaire).
    pub listed: bool,
}

/// A community in an instance's directory (spec § 9, Annuaire).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirectoryEntry {
    pub id: String,
    pub name: String,
    pub about: String,
    pub members: u32,
    /// To pass to `join`.
    pub invite: String,
}

/// A community's emoji (NIP-30): `:name:` in a message shows its image.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Emoji {
    pub name: String,
    pub url: String,
}

/// At most this many per community.
pub const MAX_EMOJI: usize = 50;
/// A forum topic's title, at most, in bytes.
pub const MAX_SUBJECT: usize = 100;
/// A community's rules, at most, in bytes.
pub const MAX_RULES: usize = 2000;
/// An emoji's image, at most.
pub const MAX_EMOJI_SIZE: usize = 256 * 1024;

/// `[A-Za-z0-9_]{2,32}`.
pub fn emoji_name_ok(name: &str) -> bool {
    (2..=32).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// What `update_community` changes; `None` keeps it (spec § 9, Réglages).
#[derive(Debug, Default, Deserialize)]
pub struct CommunityEdit {
    pub name: Option<String>,
    pub about: Option<String>,
    /// The whole list, highest first, `everyone` last.
    pub roles: Option<Vec<Role>>,
    /// Gives the community away (owner only).
    pub owner: Option<PublicKey>,
    /// Its rules, empty to remove them (`manage_community`, 2000 bytes at most).
    pub rules: Option<String>,
    /// Its automod list, empty to remove it (same limits).
    pub automod: Option<String>,
    /// Show it in the instance's directory, with a new lasting invite, or not.
    pub listed: Option<bool>,
    /// Every category, in order (`manage_channels`).
    pub categories: Option<Vec<Category>>,
    /// Every channel, in order, each in its category (`manage_channels`).
    pub channels: Option<Vec<Placement>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Category {
    pub id: String,
    pub name: String,
}

/// Where a channel sits: its place in the list, and its category.
#[derive(Debug, Clone, Deserialize)]
pub struct Placement {
    pub id: String,
    pub category: Option<String>,
}

/// What `edit_channel` changes; `None` keeps it. 0 turns slow mode or the limit off.
#[derive(Debug, Default, Deserialize)]
pub struct ChannelEdit {
    pub name: Option<String>,
    pub topic: Option<String>,
    pub slowmode: Option<u32>,
    pub user_limit: Option<u32>,
    /// Every override of the channel (`manage_roles` for what changes).
    pub overrides: Option<Vec<ChannelOverride>>,
}

/// What a channel allows and denies one target: a role id, `everyone` or a key (spec § 9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelOverride {
    pub target: String,
    pub allow: Vec<String>,
    pub deny: Vec<String>,
}

/// One entry per target, from a channel's allow and deny tags.
fn override_views(overrides: &[Override]) -> Vec<ChannelOverride> {
    let mut out: Vec<ChannelOverride> = Vec::new();
    for o in overrides {
        let i = match out.iter().position(|v| v.target == o.target) {
            Some(i) => i,
            None => {
                out.push(ChannelOverride {
                    target: o.target.clone(),
                    allow: Vec::new(),
                    deny: Vec::new(),
                });
                out.len() - 1
            }
        };
        let side = if o.allow {
            &mut out[i].allow
        } else {
            &mut out[i].deny
        };
        side.extend(o.perms.names());
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Channel {
    pub id: String,
    pub name: String,
    /// A voice channel (NIP-29 `livekit`, spec § 11).
    pub voice: bool,
    /// A forum: each message outside a thread opens a topic (spec § 9, Forum).
    pub forum: bool,
    /// Who is in it, by the relay's 39004 (voice channels only).
    pub participants: Vec<PublicKey>,
    /// Who of them moderators muted, or deafened (spec § 11, Modération vocale).
    pub muted: Vec<PublicKey>,
    pub deafened: Vec<PublicKey>,
    /// My permissions in this channel (spec § 9).
    pub perms: Vec<String>,
    /// Its category's id; none: above the categories.
    pub category: Option<String>,
    pub topic: Option<String>,
    /// Seconds between two messages of a member, 0: off.
    pub slowmode: u32,
    /// Most people in a voice channel, 0: no limit.
    pub user_limit: u32,
    /// A member without roles can't see it (spec § 9, Salons privés).
    pub private: bool,
    pub overrides: Vec<ChannelOverride>,
    /// A message from someone else since I last read it (text channels).
    pub unread: bool,
    /// Of those, the ones that mention me.
    pub mentions: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Member {
    pub pubkey: PublicKey,
    pub roles: Vec<String>,
    /// The community's owner (spec § 9).
    pub owner: bool,
    /// Strictly below me in the hierarchy: I may act on them, given the permission.
    pub manageable: bool,
    /// The color of their highest colored role.
    pub color: Option<String>,
    /// Their highest `hoist` role: the section they're listed under.
    pub hoist: Option<String>,
    /// End of their timeout (unix seconds), 0: none (spec § 9, Modération).
    pub timeout: u64,
}

/// An invite that still works (spec § 9, Invitations).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InviteInfo {
    pub code: String,
    /// What to share: `<host>'<community>/<code>`.
    pub text: String,
    pub author: PublicKey,
    pub created_at: u64,
    /// Unix seconds, 0: never.
    pub expires: u64,
    /// 0: no limit.
    pub max_uses: u32,
    /// Joins with it, as far as I may see them (0 without `manage_invites`).
    pub uses: u32,
}

/// A banned key, from its `9001` (spec § 9, Modération).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Ban {
    pub pubkey: PublicKey,
    pub by: PublicKey,
    pub reason: Option<String>,
    pub at: u64,
}

/// One line of the audit log (spec § 9, Modération), newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AuditEntry {
    pub id: EventId,
    pub at: u64,
    pub actor: PublicKey,
    /// `roles`, `timeout`, `kick`, `ban`, `unban`, `delete_message`, `edit`,
    /// `create_channel`, `delete_channel` or `leave`.
    pub action: &'static str,
    pub target: Option<PublicKey>,
    /// Where it happened, when it's a channel.
    pub channel: Option<String>,
    pub reason: Option<String>,
    /// `roles`: the roles given (none: plain member).
    pub roles: Vec<String>,
    /// `timeout`: its end, 0: lifted.
    pub until: u64,
}

/// What an accepted moderation event means for the log; None: not part of it.
fn audit_entry(ev: &Event, community: &str) -> Option<AuditEntry> {
    let tag = |name: &str| tag_values(ev, name).next().map(str::to_string);
    let target = tag("p").and_then(|p| PublicKey::from_hex(&p).ok());
    let group = tag("h")?;
    let mut entry = AuditEntry {
        id: ev.id,
        at: ev.created_at.as_secs(),
        actor: ev.pubkey,
        action: "edit",
        target,
        channel: (group != community).then_some(group),
        reason: (!ev.content.is_empty()).then(|| ev.content.clone()),
        roles: Vec::new(),
        until: 0,
    };
    entry.action = match ev.kind {
        Kind::GroupPutUser => match tag("timeout") {
            Some(until) => {
                entry.until = until.parse().unwrap_or_default();
                "timeout"
            }
            None => {
                entry.roles = admins(ev).into_values().next().unwrap_or_default();
                "roles"
            }
        },
        Kind::GroupRemoveUser if ev.tags.iter().any(|t| t.as_slice() == ["ban"]) => "ban",
        Kind::GroupRemoveUser => "kick",
        Kind::GroupDeleteEvent => match tag("k").as_deref() {
            Some("9001") => "unban",
            Some("9") if target.is_some_and(|t| t != ev.pubkey) => "delete_message",
            _ => return None,
        },
        Kind::GroupEditMetadata => "edit",
        Kind::GroupCreateGroup if entry.channel.is_some() => "create_channel",
        Kind::GroupDeleteGroup if entry.channel.is_some() => "delete_channel",
        Kind::GroupLeaveRequest => "leave",
        _ => return None,
    };
    Some(entry)
}

/// Running timeouts of a `39002`: `["timeout", key, unix]`.
fn timeouts(ev: &Event, now: u64) -> HashMap<PublicKey, u64> {
    ev.tags
        .iter()
        .filter_map(|tag| match tag.as_slice() {
            [k, pk, until, ..] if k == "timeout" => Some((
                PublicKey::from_hex(pk).ok()?,
                until.parse::<u64>().ok().filter(|u| *u > now)?,
            )),
            _ => None,
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChannelMessage {
    pub id: EventId,
    pub channel: String,
    pub author: PublicKey,
    /// The caption when there's an attachment.
    pub text: String,
    pub created_at: Timestamp,
    pub attachment: Option<Attachment>,
    /// The message this one answers (NIP-C7 `q`).
    pub reply_to: Option<ReplyTo>,
    /// By emoji, in the order they first came.
    pub reactions: Vec<Reaction>,
    pub pinned: bool,
    /// Who it mentions: keys (hex), role ids, `everyone` (spec § 9, Messages).
    pub mentions: Vec<String>,
    /// It mentions me (and isn't mine).
    pub mention: bool,
    /// When its author last edited it (spec § 9, Modification).
    pub edited: Option<Timestamp>,
    /// The page of its first link, read by its author (spec § 9, Aperçu de lien).
    pub preview: Option<crate::preview::Preview>,
    /// The root of the thread it's in (spec § 9, Fil): not shown in the channel.
    pub thread: Option<EventId>,
    /// A forum topic's title (spec § 9, Forum), 100 bytes at most.
    pub subject: Option<String>,
    /// A root: how many messages its thread has, and when the last came.
    pub replies: u32,
    pub last_reply: Option<Timestamp>,
    /// A poll, with its votes (spec § 9, Sondage).
    pub poll: Option<crate::poll::Poll>,
    /// A scheduled event, with its answers (spec § 9, Événement).
    pub schedule: Option<crate::calendar::Schedule>,
    /// Hidden from members by automod: only those who may manage messages see it.
    pub automod: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReplyTo {
    pub id: EventId,
    pub author: PublicKey,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Reaction {
    pub emoji: String,
    pub count: u32,
    /// One of them is mine.
    pub mine: bool,
}

/// Older messages arrive from catching up: they don't notify.
const RECENT_SECS: u64 = 120;

/// `<host>'<community>/<code>#<metadata key>` (spec § 9, Invitations; § 13).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invite {
    pub host: String,
    pub community: String,
    pub code: String,
    /// The community's metadata key, never sent to the relay.
    pub key: Option<meta::Key>,
}

impl Invite {
    pub fn parse(text: &str) -> Result<Self> {
        let bad = || Error::Invalid("not a community invite".into());
        let (text, key) = match text.trim().split_once('#') {
            Some((text, key)) => (text, Some(meta::decode(key).ok_or_else(bad)?)),
            None => (text.trim(), None),
        };
        let (host, rest) = text.split_once('\'').ok_or_else(bad)?;
        let (community, code) = rest.split_once('/').ok_or_else(bad)?;
        let code = code.to_uppercase();
        let host_ok = !host.is_empty() && !host.contains(['/', '@', ' ']);
        if !host_ok
            || !is_id(community)
            || code.len() != INVITE_LEN
            || !code.bytes().all(|b| link::ALPHABET.contains(&b))
        {
            return Err(bad());
        }
        Ok(Self {
            host: host.to_lowercase(),
            community: community.into(),
            code,
            key,
        })
    }

    /// The community's relay: `wss://`, `ws://` for a local dev instance.
    pub fn relay(&self) -> String {
        let scheme = if is_local_host(&self.host) {
            "ws"
        } else {
            "wss"
        };
        format!("{scheme}://{}", self.host)
    }
}

impl std::fmt::Display for Invite {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}'{}/{}", self.host, self.community, self.code)?;
        match &self.key {
            Some(key) => write!(f, "#{}", meta::encode(key)),
            None => Ok(()),
        }
    }
}

/// Something to refresh, from `Session::listen`.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Update {
    /// My relay connected, or dropped (nostr-sdk reconnects by itself).
    Relay {
        online: bool,
    },
    Dm {
        message: crate::dm::Message,
        /// From a room where I never wrote: don't notify.
        request: bool,
    },
    /// My blocks changed (another device): read DMs and channels again.
    Blocks,
    /// DM conversations changed (a group's members, spec § 15; a reaction or a
    /// deletion, § 5): read them again.
    Rooms,
    ChannelMessage {
        message: ChannelMessage,
        /// Notify (my level for its community says so): `#channel · community`.
        notify: Option<String>,
    },
    Deleted {
        channel: String,
        ids: Vec<EventId>,
    },
    /// Reactions or pins of `channel` changed: read its messages again.
    ChannelChanged {
        channel: String,
    },
    /// My communities, their channels or members changed: read them again.
    Communities,
    /// Someone calls me (spec § 11): ring until `until`, a `call-end` for
    /// this call, or I join or decline.
    Ring {
        message: crate::dm::Message,
        until: Timestamp,
    },
    /// The voice channel or call I'm in changed; `None`: I'm in none.
    Voice {
        state: Option<crate::voice::VoiceState>,
    },
    /// Who I see online (spec § 12), everyone else being offline.
    Presence {
        online: HashMap<PublicKey, crate::presence::Status>,
    },
    /// `who` is typing in `channel`, or in the DM conversation `room` (spec § 9, § 5).
    Typing {
        who: PublicKey,
        channel: Option<String>,
        room: Option<Vec<PublicKey>>,
    },
    /// Someone read up to a message of the DM conversation `room` (spec § 5).
    Read {
        room: Vec<PublicKey>,
        receipt: crate::receipt::Receipt,
    },
    /// Another device changed my status.
    Status {
        status: crate::presence::Status,
    },
    /// A moderator moves me to voice `channel` (spec § 11, Modération
    /// vocale): join it (`join_voice_channel`), which leaves this one.
    VoiceMove {
        community: String,
        channel: String,
    },
}

impl Session {
    /// Creates a community on my instance, with a first `general` channel.
    pub async fn create_community(&self, name: &str) -> Result<Community> {
        let relay = self.account().relay.clone();
        let id = random_id()?;
        self.group_event(&relay, Kind::GroupCreateGroup, &id, [], "")
            .await?;
        self.add_to_list(&id, &relay, Some(meta::new_key()?))
            .await?;
        self.edit_community(&id, |meta, _| meta.name = name.into())
            .await?;
        self.create_channel(&id, "general", false, false, None)
            .await?;
        self.community(&id)
            .await?
            .ok_or_else(|| Error::Server("community not published".into()))
    }

    /// `manage_channels`: one 9007, the relay adds it at the end of the
    /// community (spec § 9, Salons et catégories). A voice channel or a
    /// forum stays one; not both.
    pub async fn create_channel(
        &self,
        community: &str,
        name: &str,
        voice: bool,
        forum: bool,
        category: Option<&str>,
    ) -> Result<Channel> {
        if voice && forum {
            return Err(Error::Invalid("a voice channel is not a forum".into()));
        }
        let relay = self.relay_of(community).await?;
        let id = random_id()?;
        let name = meta::seal_with(self.meta_key(community).await?.as_ref(), name)?;
        let mut tags = vec![
            Tag::parse(["parent", community])?,
            Tag::parse(["name", &name])?,
        ];
        if voice {
            tags.push(Tag::parse(["livekit"])?);
        }
        if forum {
            tags.push(Tag::parse(["forum"])?);
        }
        if let Some(category) = category {
            tags.push(Tag::parse(["category", category])?);
        }
        self.group_event(&relay, Kind::GroupCreateGroup, &id, tags, "")
            .await?;
        self.sync_community(community, &relay).await?;
        self.communities()
            .await?
            .into_iter()
            .find(|c| c.id == community)
            .and_then(|c| c.channels.into_iter().find(|ch| ch.id == id))
            .ok_or_else(|| Error::Server("channel not published".into()))
    }

    /// `manage_channels` in it: name, topic, slow mode, user limit. Sends all
    /// of its settings, read just before (spec § 9).
    pub async fn edit_channel(
        &self,
        community: &str,
        channel: &str,
        edit: ChannelEdit,
    ) -> Result<()> {
        let relay = self.relay_of(community).await?;
        self.fetch_state(&relay, &[channel.to_string()]).await?;
        let key = self.relay_key(&relay).await?;
        let mut meta = self
            .metadata(key, channel)
            .await?
            .ok_or_else(|| Error::Server("channel state not found".into()))?;
        if let Some(name) = edit.name {
            meta.name = name;
        }
        if let Some(topic) = edit.topic {
            meta.about = Some(topic).filter(|t| !t.is_empty());
        }
        let slowmode = edit.slowmode.unwrap_or(meta.slowmode);
        let limit = edit.user_limit.unwrap_or(meta.user_limit);
        let mk = self.meta_key(community).await?;
        let mut tags = vec![
            Tag::parse(["name", &meta::seal_with(mk.as_ref(), &meta.name)?])?,
            Tag::parse(["parent", community])?,
        ];
        if let Some(about) = &meta.about {
            tags.push(Tag::parse([
                "about",
                &meta::seal_with(mk.as_ref(), about)?,
            ])?);
        }
        if meta.voice {
            tags.push(Tag::parse(["livekit"])?);
        }
        if meta.forum {
            tags.push(Tag::parse(["forum"])?);
        }
        if slowmode > 0 {
            tags.push(Tag::parse(["slowmode", &slowmode.to_string()])?);
        }
        if limit > 0 {
            tags.push(Tag::parse(["user_limit", &limit.to_string()])?);
        }
        // Unchanged unless edited: the relay keeps what's sent.
        let overrides = edit
            .overrides
            .unwrap_or_else(|| override_views(&meta.overrides));
        for o in &overrides {
            for (kind, perms) in [("allow", &o.allow), ("deny", &o.deny)] {
                if !perms.is_empty() {
                    let mut tag = vec![kind, o.target.as_str()];
                    tag.extend(perms.iter().map(String::as_str));
                    tags.push(Tag::parse(tag)?);
                }
            }
        }
        self.group_event(&relay, Kind::GroupEditMetadata, channel, tags, "")
            .await?;
        self.sync_community(community, &relay).await
    }

    /// `manage_channels` in it: the relay takes it off the community.
    pub async fn delete_channel(&self, community: &str, channel: &str) -> Result<()> {
        let relay = self.relay_of(community).await?;
        self.group_event(&relay, Kind::GroupDeleteGroup, channel, [], "")
            .await?;
        self.sync_community(community, &relay).await
    }

    /// A reusable invite (admins and moderators), to share as text.
    pub async fn invite(&self, community: &str) -> Result<String> {
        self.invite_with(community, 0, 0).await
    }

    /// An invite that stops at `expires` (unix seconds) or after `max_uses`
    /// joins; 0: no limit (spec § 9, Invitations).
    pub async fn invite_with(
        &self,
        community: &str,
        expires: u64,
        max_uses: u32,
    ) -> Result<String> {
        let relay = self.relay_of(community).await?;
        let code = link::random(link::ALPHABET, INVITE_LEN)?;
        let mut tags = vec![Tag::parse(["code", &code])?];
        if expires > 0 {
            tags.push(Tag::parse(["expiration", &expires.to_string()])?);
        }
        if max_uses > 0 {
            tags.push(Tag::parse(["max_uses", &max_uses.to_string()])?);
        }
        self.group_event(&relay, Kind::GroupCreateInvite, community, tags, "")
            .await?;
        Ok(Invite {
            host: host_of(&relay).into(),
            community: community.into(),
            code,
            key: self.meta_key(community).await?,
        }
        .to_string())
    }

    /// The communities listed by `instance` (my own if empty), most members
    /// first; only those whose invite is for that instance (spec § 9, Annuaire).
    pub async fn directory(&self, instance: &str) -> Result<Vec<DirectoryEntry>> {
        let host = match instance.trim().to_lowercase() {
            i if i.is_empty() => host_of(&self.account().relay).to_string(),
            i if i.contains(['/', '@', ' ', '?', '#']) => {
                return Err(Error::Invalid("not an instance".into()));
            }
            i => i,
        };
        let scheme = if is_local_host(&host) {
            "http"
        } else {
            "https"
        };
        let url = format!("{scheme}://{host}/.well-known/chaton/communities");
        let list: Vec<DirectoryEntry> = http()
            .get(url)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(list
            .into_iter()
            .filter(|l| {
                Invite::parse(&l.invite).is_ok_and(|i| i.host == host && i.community == l.id)
            })
            .collect())
    }

    /// The invites I may see that still work, newest first: all of them with
    /// `manage_invites` or `view_audit_log`, else mine (without their uses).
    pub async fn invites(&self, community: &str) -> Result<Vec<InviteInfo>> {
        let relay = self.relay_of(community).await?;
        let filter = Filter::new()
            .kinds([Kind::GroupCreateInvite, Kind::GroupJoinRequest])
            .custom_tag(SingleLetterTag::LOWERCASE_H, community);
        let events = self
            .client
            .fetch_events(ReqTarget::single(&relay, [filter]))
            .timeout(TIMEOUT)
            .await?;
        let now = Timestamp::now().as_secs();
        let key = self.meta_key(community).await?;
        let uses = |code: &str| {
            events
                .iter()
                .filter(|e| e.kind == Kind::GroupJoinRequest)
                .filter(|e| tag_values(e, "code").any(|c| c == code))
                .count() as u32
        };
        let number = |e: &Event, name: &str| -> u64 {
            tag_values(e, name)
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or_default()
        };
        let mut out: Vec<InviteInfo> = events
            .iter()
            .filter(|e| e.kind == Kind::GroupCreateInvite)
            .filter_map(|e| {
                let code = tag_values(e, "code").next()?.to_string();
                let info = InviteInfo {
                    text: Invite {
                        host: host_of(&relay).into(),
                        community: community.into(),
                        code: code.clone(),
                        key,
                    }
                    .to_string(),
                    uses: uses(&code),
                    code,
                    author: e.pubkey,
                    created_at: e.created_at.as_secs(),
                    expires: number(e, "expiration"),
                    max_uses: number(e, "max_uses") as u32,
                };
                let live = (info.expires == 0 || info.expires > now)
                    && (info.max_uses == 0 || info.uses < info.max_uses);
                live.then_some(info)
            })
            .collect();
        out.sort_by_key(|i| std::cmp::Reverse(i.created_at));
        Ok(out)
    }

    /// Revokes the invite `code`: mine, or anyone's with `manage_invites`.
    pub async fn revoke_invite(&self, community: &str, code: &str) -> Result<()> {
        let relay = self.relay_of(community).await?;
        let filter = Filter::new()
            .kind(Kind::GroupCreateInvite)
            .custom_tag(SingleLetterTag::LOWERCASE_H, community);
        let events = self
            .client
            .fetch_events(ReqTarget::single(&relay, [filter]))
            .timeout(TIMEOUT)
            .await?;
        let Some(invite) = events
            .iter()
            .find(|e| tag_values(e, "code").any(|c| c == code))
        else {
            return Ok(()); // gone already
        };
        let tags = [Tag::event(invite.id), Tag::parse(["k", "9009"])?];
        self.group_event(&relay, Kind::GroupDeleteEvent, community, tags, "")
            .await
            .map(drop)
    }

    /// Joins with an invite, then lists the community for my other devices (10009).
    pub async fn join(&self, invite: &str) -> Result<Community> {
        let invite = Invite::parse(invite)?;
        let relay = invite.relay();
        self.ensure_relay(&relay).await?;
        let joined = self
            .group_event(
                &relay,
                Kind::GroupJoinRequest,
                &invite.community,
                [
                    Tag::parse(["code", &invite.code])?,
                    // Where I come from: the host checks it (spec federation § 6).
                    Tag::parse(["nip05", &self.account().handle])?,
                ],
                "",
            )
            .await;
        match joined {
            // Already in, e.g. from another device: just list it.
            Err(Error::NotDelivered(reason)) if reason.contains("duplicate:") => {}
            Err(Error::NotDelivered(reason)) if reason.contains("invite code") => {
                return Err(Error::InvalidInvite);
            }
            other => drop(other?),
        }
        self.add_to_list(&invite.community, &relay, invite.key)
            .await?;
        self.sync_community(&invite.community, &relay).await?;
        self.community(&invite.community)
            .await?
            .ok_or_else(|| Error::Server("community state not found".into()))
    }

    pub async fn leave(&self, community: &str) -> Result<()> {
        let relay = self.relay_of(community).await?;
        self.group_event(&relay, Kind::GroupLeaveRequest, community, [], "")
            .await?;
        let mut list = self.listed().await?;
        list.retain(|l| l.id != community);
        self.publish_list(&list).await?;
        self.client.unsubscribe(&subscription(community)).await?;
        Ok(())
    }

    /// My communities, in the order of my list. Hidden until their state is
    /// synced, and once I'm no longer a member.
    pub async fn communities(&self) -> Result<Vec<Community>> {
        let mut all = Vec::new();
        for (id, _) in self.group_list().await? {
            if let Some(c) = self.community(&id).await? {
                all.push(c);
            }
        }
        Ok(all)
    }

    pub async fn members(&self, community: &str) -> Result<Vec<Member>> {
        let key = self.relay_key(&self.relay_of(community).await?).await?;
        let Some(members) = self.state(key, Kind::GroupMembers, community).await? else {
            return Ok(Vec::new());
        };
        let roles = self
            .state(key, Kind::GroupAdmins, community)
            .await?
            .map(|ev| admins(&ev))
            .unwrap_or_default();
        let policy = self.policy(key, community).await?;
        let me = self.account().pubkey;
        let timeouts = timeouts(&members, Timestamp::now().as_secs());
        fn as_member<'a>(
            roles: &'a HashMap<PublicKey, Vec<String>>,
            pk: &PublicKey,
            hex: &'a str,
        ) -> perms::Member<'a> {
            perms::Member {
                pubkey: hex,
                roles: roles.get(pk).map(Vec::as_slice).unwrap_or_default(),
                timeout: 0,
            }
        }
        let me_hex = me.to_hex();
        let mut all: Vec<Member> = tag_values(&members, "p")
            .filter_map(|pk| PublicKey::from_hex(pk).ok())
            .map(|pubkey| {
                let hex = pubkey.to_hex();
                let mine = roles.get(&pubkey).map(Vec::as_slice).unwrap_or_default();
                let highest = |pick: &dyn Fn(&perms::Role) -> bool| {
                    policy
                        .roles
                        .iter()
                        .find(|r| mine.contains(&r.id) && pick(r))
                };
                Member {
                    color: highest(&|r| !r.color.is_empty()).map(|r| r.color.clone()),
                    hoist: highest(&|r| r.attrs.iter().any(|a| a == "hoist")).map(|r| r.id.clone()),
                    roles: mine.to_vec(),
                    owner: hex == policy.owner,
                    timeout: timeouts.get(&pubkey).copied().unwrap_or_default(),
                    manageable: policy.outranks(
                        &as_member(&roles, &me, &me_hex),
                        &as_member(&roles, &pubkey, &hex),
                    ),
                    pubkey,
                }
            })
            .collect();
        all.sort_by_key(|m| m.pubkey);
        Ok(all)
    }

    /// Who handles reports: `manage_messages` in the community, owner
    /// included, channel exceptions aside (spec § 9, Modération).
    pub(crate) async fn moderators(&self, community: &str) -> Result<Vec<PublicKey>> {
        let key = self.relay_key(&self.relay_of(community).await?).await?;
        let policy = self.policy(key, community).await?;
        let now = Timestamp::now().as_secs();
        Ok(self
            .members(community)
            .await?
            .into_iter()
            .filter(|m| {
                let hex = m.pubkey.to_hex();
                let m = perms::Member {
                    pubkey: &hex,
                    roles: &m.roles,
                    timeout: 0,
                };
                policy.effective(&m, None, now).has("manage_messages")
            })
            .map(|m| m.pubkey)
            .collect())
    }

    /// Gives `pubkey` exactly `roles` (none = plain member). Admins only.
    pub async fn set_roles(
        &self,
        community: &str,
        pubkey: PublicKey,
        roles: &[&str],
    ) -> Result<()> {
        let relay = self.relay_of(community).await?;
        let pk = pubkey.to_hex();
        let tag = Tag::parse([&["p", pk.as_str()], roles].concat())?;
        self.group_event(&relay, Kind::GroupPutUser, community, [tag], "")
            .await
            .map(drop)
    }

    /// Admins and moderators; a moderator can't remove an admin.
    pub async fn remove_member(
        &self,
        community: &str,
        pubkey: PublicKey,
        reason: &str,
    ) -> Result<()> {
        let relay = self.relay_of(community).await?;
        let tag = Tag::parse(["p", &pubkey.to_hex()])?;
        let reason = meta::seal_fresh(self.meta_key(community).await?.as_ref(), reason)?;
        self.group_event(&relay, Kind::GroupRemoveUser, community, [tag], &reason)
            .await
            .map(drop)
    }

    /// Removes `pubkey` for good, member or not (spec § 9, Modération). `ban_members`.
    pub async fn ban(&self, community: &str, pubkey: PublicKey, reason: &str) -> Result<()> {
        let relay = self.relay_of(community).await?;
        let tags = [Tag::parse(["p", &pubkey.to_hex()])?, Tag::parse(["ban"])?];
        let reason = meta::seal_fresh(self.meta_key(community).await?.as_ref(), reason)?;
        self.group_event(&relay, Kind::GroupRemoveUser, community, tags, &reason)
            .await
            .map(drop)
    }

    /// Lets `pubkey` back in: deletes its ban. `ban_members`.
    pub async fn unban(&self, community: &str, pubkey: PublicKey) -> Result<()> {
        let relay = self.relay_of(community).await?;
        let bans = self.ban_events(community, &relay).await?;
        let Some(ban) = bans
            .iter()
            .find(|ev| tag_values(ev, "p").any(|p| p == pubkey.to_hex()))
        else {
            return Ok(()); // not banned (any more)
        };
        let tags = [
            Tag::event(ban.id),
            Tag::parse(["k", "9001"])?,
            Tag::parse(["p", &pubkey.to_hex()])?,
        ];
        self.group_event(&relay, Kind::GroupDeleteEvent, community, tags, "")
            .await
            .map(drop)
    }

    /// Keeps `pubkey` from writing and talking until `until` (unix seconds,
    /// 28 days at most), 0 lifts it. `moderate_members`.
    pub async fn timeout(
        &self,
        community: &str,
        pubkey: PublicKey,
        until: u64,
        reason: &str,
    ) -> Result<()> {
        let relay = self.relay_of(community).await?;
        let tags = [
            Tag::parse(["p", &pubkey.to_hex()])?,
            Tag::parse(["timeout", &until.to_string()])?,
        ];
        let reason = meta::seal_fresh(self.meta_key(community).await?.as_ref(), reason)?;
        self.group_event(&relay, Kind::GroupPutUser, community, tags, &reason)
            .await
            .map(drop)
    }

    /// Who is banned, newest first. `view_audit_log` (the relay serves the bans only then).
    pub async fn bans(&self, community: &str) -> Result<Vec<Ban>> {
        let relay = self.relay_of(community).await?;
        let mut bans: Vec<Ban> = self
            .ban_events(community, &relay)
            .await?
            .into_iter()
            .filter_map(|ev| {
                let pubkey = PublicKey::from_hex(tag_values(&ev, "p").next()?).ok()?;
                Some(Ban {
                    pubkey,
                    by: ev.pubkey,
                    reason: (!ev.content.is_empty()).then_some(ev.content),
                    at: ev.created_at.as_secs(),
                })
            })
            .collect();
        for b in &mut bans {
            if let Some(reason) = &b.reason {
                b.reason = Some(self.reveal(reason).await);
            }
        }
        bans.sort_by_key(|b| std::cmp::Reverse(b.at));
        Ok(bans)
    }

    /// The running bans: `9001` `["ban"]` that no unban (`9005` `["k", "9001"]`) names.
    async fn ban_events(&self, community: &str, relay: &str) -> Result<Vec<Event>> {
        let bans = Filter::new()
            .kind(Kind::GroupRemoveUser)
            .custom_tag(SingleLetterTag::LOWERCASE_H, community);
        let unbans = Filter::new()
            .kind(Kind::GroupDeleteEvent)
            .custom_tag(SingleLetterTag::LOWERCASE_H, community)
            .custom_tag(SingleLetterTag::LOWERCASE_K, "9001");
        let events = self
            .client
            .fetch_events(ReqTarget::single(relay, [bans, unbans]))
            .timeout(TIMEOUT)
            .await?;
        let lifted: Vec<&str> = events
            .iter()
            .filter(|ev| ev.kind == Kind::GroupDeleteEvent)
            .flat_map(|ev| tag_values(ev, "e"))
            .collect();
        Ok(events
            .iter()
            .filter(|ev| ev.kind == Kind::GroupRemoveUser)
            .filter(|ev| ev.tags.iter().any(|t| t.as_slice() == ["ban"]))
            .filter(|ev| !lifted.contains(&ev.id.to_hex().as_str()))
            .cloned()
            .collect())
    }

    /// The last moderation actions in the community and its channels, newest first. `view_audit_log`.
    pub async fn audit_log(&self, community: &str) -> Result<Vec<AuditEntry>> {
        let relay = self.relay_of(community).await?;
        let key = self.relay_key(&relay).await?;
        let mut groups = self
            .metadata(key, community)
            .await?
            .map(|m| m.children)
            .unwrap_or_default();
        groups.push(community.to_string());
        let filter = Filter::new()
            .kinds([
                Kind::GroupPutUser,
                Kind::GroupRemoveUser,
                Kind::GroupEditMetadata,
                Kind::GroupDeleteEvent,
                Kind::GroupCreateGroup,
                Kind::GroupDeleteGroup,
                Kind::GroupLeaveRequest,
            ])
            .custom_tags(SingleLetterTag::LOWERCASE_H, groups)
            .limit(AUDIT_LIMIT);
        let mut events = self
            .client
            .fetch_events(ReqTarget::single(&relay, [filter.clone()]))
            .timeout(TIMEOUT)
            .await?;
        // And the message deletions I opened: the relay doesn't see them (spec § 13).
        events.extend(self.client.database().query(filter).await?);
        // The relay's own (joins, departures it records) aren't anyone's action.
        let mut log: Vec<AuditEntry> = events
            .iter()
            .filter(|ev| ev.pubkey != key)
            .filter_map(|ev| audit_entry(ev, community))
            .collect();
        for e in &mut log {
            if let Some(reason) = &e.reason {
                e.reason = Some(self.reveal(reason).await);
            }
        }
        log.sort_by_key(|e| std::cmp::Reverse(e.at));
        Ok(log)
    }

    /// Messages of `channel`, oldest first, without the deleted ones.
    pub async fn channel_messages(&self, channel: &str) -> Result<Vec<ChannelMessage>> {
        let in_channel = Filter::new().custom_tag(SingleLetterTag::LOWERCASE_H, channel);
        let db = self.client.database();
        let messages = db.query(in_channel.clone().kind(Kind::ChatMessage)).await?;
        let deletions = db
            .query(in_channel.clone().kind(Kind::GroupDeleteEvent))
            .await?;
        let reactions = db.query(in_channel.clone().kind(Kind::Reaction)).await?;
        let votes = db.query(in_channel.clone().kind(crate::poll::VOTE)).await?;
        let rsvps = db
            .query(in_channel.clone().kind(crate::calendar::RSVP))
            .await?;
        let pins = db.query(in_channel.kind(SET_PINS)).await?;
        let blocked = self.blocks().await?.keys;
        let shown = messages.iter().filter(|m| !blocked.contains(&m.pubkey));
        let mut all = visible(shown, deletions.iter());
        let gone: HashSet<&str> = deletions.iter().flat_map(|d| tag_values(d, "e")).collect();
        let reactions: Vec<&Event> = reactions
            .iter()
            .filter(|r| !gone.contains(r.id.to_hex().as_str()) && !blocked.contains(&r.pubkey))
            .collect();
        let pinned: HashSet<&str> = pins
            .iter()
            .max_by_key(|p| (p.created_at, p.id))
            .map(|p| tag_values(p, "e").collect())
            .unwrap_or_default();
        let me = self.account().pubkey;
        let roles = match self.home(channel).await {
            Some((community, key, _)) => self.my_roles(key, &community).await,
            None => Vec::new(),
        };
        let pinged: HashSet<EventId> = messages
            .iter()
            .filter(|ev| ev.pubkey != me && mentions_me(ev, me, &roles))
            .map(|ev| ev.id)
            .collect();
        for m in &mut all {
            let id = m.id.to_hex();
            m.mention = pinged.contains(&m.id);
            m.pinned = pinned.contains(id.as_str());
            m.reactions = count_reactions(
                reactions
                    .iter()
                    .copied()
                    .filter(|r| tag_values(r, "e").any(|e| e == id)),
                me,
            );
            if let Some(poll) = &mut m.poll {
                let mine = |v: &&Event| tag_values(v, "e").next() == Some(id.as_str());
                let unblocked = |v: &&Event| !blocked.contains(&v.pubkey);
                poll.tally(votes.iter().filter(mine).filter(unblocked), me);
            }
            if let Some(s) = &mut m.schedule {
                let unblocked = rsvps.iter().filter(|r| !blocked.contains(&r.pubkey));
                s.tally(&m.id, unblocked, me);
            }
        }
        // What members don't get, shown to moderators (spec § 9, Automodération).
        if let Some((community, _, meta)) = self.home(channel).await
            && let Some(list) = meta.automod
        {
            let mods = self.moderators(&community).await.unwrap_or_default();
            if mods.contains(&me) {
                for m in &mut all {
                    m.automod = !mods.contains(&m.author) && crate::automod::hits(&list, &m.text);
                }
            }
        }
        Ok(all)
    }

    pub async fn send(&self, community: &str, channel: &str, text: &str) -> Result<ChannelMessage> {
        self.post(community, channel, text, None, &[], None).await
    }

    /// `text` in answer to message `parent` of `channel` (NIP-C7, spec § 9, Messages).
    pub async fn reply(
        &self,
        community: &str,
        channel: &str,
        text: &str,
        parent: EventId,
    ) -> Result<ChannelMessage> {
        self.post(community, channel, text, Some(parent), &[], None)
            .await
    }

    /// `text` in `channel`, answering `parent` if any, mentioning `mentions`:
    /// keys (hex), role ids or `everyone`, in the thread of `thread` if any
    /// (spec § 9, Messages).
    pub async fn post(
        &self,
        community: &str,
        channel: &str,
        text: &str,
        parent: Option<EventId>,
        mentions: &[String],
        thread: Option<EventId>,
    ) -> Result<ChannelMessage> {
        let relay = self.relay_of(community).await?;
        let mut tags = Vec::new();
        let mut people = HashSet::new();
        if let Some(parent) = parent {
            let author = self.author_of(parent).await?;
            tags.push(Tag::parse([
                "q",
                &parent.to_hex(),
                &relay,
                &author.to_hex(),
            ])?);
            people.insert(author);
        }
        for m in mentions {
            match PublicKey::from_hex(m) {
                Ok(pk) => {
                    people.insert(pk);
                }
                Err(_) => tags.push(Tag::parse(["mention", m])?),
            }
        }
        tags.extend(people.into_iter().map(Tag::public_key));
        if let Some(root) = thread {
            tags.push(Tag::parse(["thread", &root.to_hex()])?);
        }
        if let Some(preview) = crate::preview::fetch(text).await {
            tags.push(preview.to_tag()?);
        }
        let ev = self
            .seal_event(community, channel, Kind::ChatMessage, tags, text)
            .await?;
        message(&ev).ok_or_else(|| Error::Invalid("empty message".into()))
    }

    /// Opens topic `subject` in forum `channel`, `text` its first message
    /// (spec § 9, Forum). Replies go in its thread.
    pub async fn post_topic(
        &self,
        community: &str,
        channel: &str,
        subject: &str,
        text: &str,
    ) -> Result<ChannelMessage> {
        let subject = subject.trim();
        if subject.is_empty() || subject.len() > MAX_SUBJECT {
            return Err(Error::Invalid("a topic's title is 1 to 100 bytes".into()));
        }
        let tags = vec![Tag::parse(["subject", subject])?];
        let ev = self
            .seal_event(community, channel, Kind::ChatMessage, tags, text.trim())
            .await?;
        message(&ev).ok_or_else(|| Error::Invalid("empty message".into()))
    }

    /// Asks `question` in `channel`, with 2 to 10 `options` (spec § 9, Sondage).
    pub async fn post_poll(
        &self,
        community: &str,
        channel: &str,
        question: &str,
        options: &[String],
        multiple: bool,
        ends_at: Option<Timestamp>,
    ) -> Result<ChannelMessage> {
        if question.trim().is_empty() {
            return Err(Error::Invalid("a poll asks a question".into()));
        }
        let tags = crate::poll::tags(options, multiple, ends_at)?;
        let ev = self
            .seal_event(community, channel, Kind::ChatMessage, tags, question.trim())
            .await?;
        message(&ev).ok_or_else(|| Error::Invalid("empty message".into()))
    }

    /// Announces an event in `channel` (spec § 9, Événement); `text` describes it.
    #[allow(clippy::too_many_arguments)]
    pub async fn post_event(
        &self,
        community: &str,
        channel: &str,
        title: &str,
        text: &str,
        start: Timestamp,
        end: Option<Timestamp>,
        location: Option<&str>,
    ) -> Result<ChannelMessage> {
        let tags = crate::calendar::tags(title, start, end, location)?;
        let ev = self
            .seal_event(community, channel, Kind::ChatMessage, tags, text.trim())
            .await?;
        message(&ev).ok_or_else(|| Error::Invalid("empty message".into()))
    }

    /// Answers event `id` of `channel`: `accepted`, `tentative` or `declined`.
    pub async fn rsvp(
        &self,
        community: &str,
        channel: &str,
        id: EventId,
        status: &str,
    ) -> Result<()> {
        if !crate::calendar::STATUSES.contains(&status) {
            return Err(Error::Invalid("unknown answer".into()));
        }
        let hex = id.to_hex();
        let tags = [
            Tag::identifier(&hex),
            Tag::event(id),
            Tag::parse(["status", status])?,
        ];
        let mine = Filter::new().kind(crate::calendar::RSVP).event(id);
        let at = self.after_mine(mine).await?;
        let mut all = vec![Tag::parse(["h", channel])?];
        all.extend(tags);
        let answer = event::builder(crate::calendar::RSVP, all, "")?.custom_created_at(at);
        self.send_sealed(community, channel, answer).await.map(drop)
    }

    /// The events of `community` not over yet, in the channels I read, soonest first.
    pub async fn upcoming_events(&self, community: &str) -> Result<Vec<ChannelMessage>> {
        let Some(c) = self.community(community).await? else {
            return Ok(Vec::new());
        };
        let now = Timestamp::now();
        let mut all = Vec::new();
        for ch in c.channels.iter().filter(|ch| !ch.voice) {
            let shown = self.channel_messages(&ch.id).await?.into_iter();
            all.extend(shown.filter(|m| m.schedule.as_ref().is_some_and(|s| s.upcoming(now))));
        }
        all.sort_by_key(|m| m.schedule.as_ref().map(|s| s.start));
        Ok(all)
    }

    /// Votes for `choices` (option ids) on poll `poll` of `channel`; none takes my vote back.
    pub async fn vote(
        &self,
        community: &str,
        channel: &str,
        poll: EventId,
        choices: &[String],
    ) -> Result<()> {
        let mut tags = vec![Tag::parse(["h", channel])?, Tag::event(poll)];
        for c in choices {
            tags.push(Tag::parse(["response", c])?);
        }
        let at = self
            .after_mine(Filter::new().kind(crate::poll::VOTE).event(poll))
            .await?;
        let vote = event::builder(crate::poll::VOTE, tags, "")?.custom_created_at(at);
        self.send_sealed(community, channel, vote).await.map(drop)
    }

    /// Now, or a second after my latest event matching `filter`: where the
    /// latest of mine wins, a second one in the same second would tie, and
    /// ties go to the larger id, so to either.
    async fn after_mine(&self, filter: Filter) -> Result<Timestamp> {
        let mine = filter.author(self.account().pubkey).limit(1);
        let after = self
            .client
            .database()
            .query(mine)
            .await?
            .first()
            .map_or(0, |e| e.created_at.as_secs() + 1);
        Ok(Timestamp::from(Timestamp::now().as_secs().max(after)))
    }

    /// Replaces the text of my message `id` of `channel` with `text`, and its
    /// mentions with `mentions` (spec § 9, Modification).
    pub async fn edit_message(
        &self,
        community: &str,
        channel: &str,
        id: EventId,
        text: &str,
        mentions: &[String],
    ) -> Result<()> {
        if self.author_of(id).await? != self.account().pubkey {
            return Err(Error::Invalid("not my message".into()));
        }
        let mut tags = vec![Tag::parse(["edit", &id.to_hex()])?];
        for m in mentions {
            tags.push(match PublicKey::from_hex(m) {
                Ok(pk) => Tag::public_key(pk),
                Err(_) => Tag::parse(["mention", m])?,
            });
        }
        self.seal_event(community, channel, Kind::ChatMessage, tags, text)
            .await
            .map(drop)
    }

    /// Reacts to message `id` of `channel` with `emoji` (NIP-25).
    pub async fn react(
        &self,
        community: &str,
        channel: &str,
        id: EventId,
        emoji: &str,
    ) -> Result<()> {
        let author = self.author_of(id).await?;
        let tags = [
            Tag::event(id),
            Tag::public_key(author),
            Tag::parse(["k", "9"])?,
        ];
        self.seal_event(community, channel, Kind::Reaction, tags, emoji)
            .await
            .map(drop)
    }

    /// Takes back my `emoji` on message `id`.
    pub async fn unreact(
        &self,
        community: &str,
        channel: &str,
        id: EventId,
        emoji: &str,
    ) -> Result<()> {
        let mine = Filter::new()
            .kind(Kind::Reaction)
            .author(self.account().pubkey)
            .event(id);
        let events = self.client.database().query(mine).await?;
        for r in events.iter().filter(|r| r.content == emoji) {
            let tags = [Tag::event(r.id), Tag::parse(["k", "7"])?];
            self.seal_event(community, channel, Kind::GroupDeleteEvent, tags, "")
                .await?;
        }
        Ok(())
    }

    /// `manage_messages`: pins or unpins message `id`; the newest pin first.
    pub async fn set_pinned(
        &self,
        community: &str,
        channel: &str,
        id: EventId,
        pinned: bool,
    ) -> Result<()> {
        // The list as I have it: the last one sent wins, mine after it.
        let current = self
            .client
            .database()
            .query(
                Filter::new()
                    .kind(SET_PINS)
                    .custom_tag(SingleLetterTag::LOWERCASE_H, channel),
            )
            .await?;
        let last = current.iter().max_by_key(|p| (p.created_at, p.id));
        let mut ids: Vec<EventId> = last
            .map(|p| {
                tag_values(p, "e")
                    .filter_map(|e| EventId::from_hex(e).ok())
                    .collect()
            })
            .unwrap_or_default();
        ids.retain(|p| *p != id);
        if pinned {
            ids.insert(0, id);
        }
        let mut tags = vec![Tag::parse(["h", channel])?];
        tags.extend(ids.into_iter().map(Tag::event));
        let after = last.map_or(0, |p| p.created_at.as_secs() + 1);
        let at = Timestamp::from(Timestamp::now().as_secs().max(after));
        let list = event::builder(SET_PINS, tags, "")?.custom_created_at(at);
        self.send_sealed(community, channel, list).await.map(drop)
    }

    async fn author_of(&self, id: EventId) -> Result<PublicKey> {
        self.client
            .database()
            .event_by_id(&id)
            .await?
            .map(|e| e.pubkey)
            .ok_or(Error::NotFound)
    }

    /// Encrypts `bytes`, uploads them to my instance and posts them in `channel`.
    pub async fn send_file(
        &self,
        community: &str,
        channel: &str,
        bytes: &[u8],
        mime: &str,
        name: &str,
        caption: &str,
    ) -> Result<ChannelMessage> {
        let file = self.upload_attachment(bytes, mime, name).await?;
        let ev = self
            .seal_event(
                community,
                channel,
                Kind::ChatMessage,
                [file.to_imeta()?],
                caption,
            )
            .await?;
        message(&ev).ok_or_else(|| Error::Invalid("empty message".into()))
    }

    /// `manage_community`: a public picture or banner, uploaded to my instance (spec § 10).
    pub async fn set_community_picture(
        &self,
        community: &str,
        bytes: Vec<u8>,
        mime: &str,
        banner: bool,
    ) -> Result<()> {
        let url = media::upload(&self.keys, &self.account().relay, bytes, mime).await?;
        self.edit_community(community, |meta, _| match banner {
            true => meta.banner = Some(url),
            false => meta.picture = Some(url),
        })
        .await
    }

    /// Adds emoji `name` to `community`, its image uploaded to my instance
    /// (shown when that's the community's). `manage_community`.
    pub async fn add_community_emoji(
        &self,
        community: &str,
        name: &str,
        bytes: Vec<u8>,
        mime: &str,
    ) -> Result<()> {
        if !emoji_name_ok(name) {
            return Err(Error::Invalid(
                "an emoji's name is 2 to 32 letters, digits or _".into(),
            ));
        }
        if bytes.len() > MAX_EMOJI_SIZE {
            return Err(Error::TooLarge);
        }
        let url = media::upload(&self.keys, &self.account().relay, bytes, mime).await?;
        // Past MAX_EMOJI, the relay refuses it.
        self.edit_community(community, |meta, _| {
            meta.emoji.retain(|e| e.name != name);
            meta.emoji.push(Emoji {
                name: name.into(),
                url,
            });
        })
        .await
    }

    /// Removes emoji `name` from `community`. `manage_community`.
    pub async fn remove_community_emoji(&self, community: &str, name: &str) -> Result<()> {
        self.edit_community(community, |meta, _| meta.emoji.retain(|e| e.name != name))
            .await
    }

    /// Name, description, roles, owner: each needs its permission (spec § 9, Réglages).
    pub async fn update_community(&self, community: &str, edit: CommunityEdit) -> Result<()> {
        let long = |v: &Option<String>| v.as_ref().is_some_and(|v| v.trim().len() > MAX_RULES);
        if long(&edit.rules) || long(&edit.automod) {
            return Err(Error::Invalid(
                "rules and automod are 2000 bytes at most".into(),
            ));
        }
        let invite = match edit.listed {
            Some(true) => Some(self.invite(community).await?),
            _ => None,
        };
        self.edit_community(community, |meta, policy| {
            if edit.listed.is_some() {
                meta.directory = invite;
            }
            if let Some(name) = edit.name {
                meta.name = name;
            }
            if let Some(about) = edit.about {
                meta.about = Some(about).filter(|a| !a.is_empty());
            }
            if let Some(roles) = edit.roles {
                policy.roles = roles;
            }
            if let Some(owner) = edit.owner {
                policy.owner = owner.to_hex();
            }
            if let Some(rules) = edit.rules {
                meta.rules = Some(rules.trim().to_string()).filter(|r| !r.is_empty());
            }
            if let Some(list) = edit.automod {
                meta.automod = Some(list.trim().to_string()).filter(|l| !l.is_empty());
            }
            if let Some(categories) = edit.categories {
                meta.categories = categories;
            }
            if let Some(channels) = edit.channels {
                meta.children = channels.iter().map(|c| c.id.clone()).collect();
                meta.placement = channels
                    .into_iter()
                    .filter_map(|c| Some((c.id, c.category?)))
                    .collect();
            }
        })
        .await
    }

    /// Owner only: deletes the community and its channels for everyone.
    pub async fn delete_community(&self, community: &str) -> Result<()> {
        let relay = self.relay_of(community).await?;
        self.group_event(&relay, Kind::GroupDeleteGroup, community, [], "")
            .await?;
        let mut list = self.listed().await?;
        list.retain(|l| l.id != community);
        self.publish_list(&list).await?;
        self.client.unsubscribe(&subscription(community)).await?;
        Ok(())
    }

    /// My own messages; any message for admins and moderators.
    pub async fn delete_message(&self, community: &str, channel: &str, id: EventId) -> Result<()> {
        // k and p say what went, and whose, for the audit log (spec § 9, Modération).
        let mut tags = vec![Tag::event(id), Tag::parse(["k", "9"])?];
        if let Some(author) = self
            .client
            .database()
            .event_by_id(&id)
            .await?
            .map(|e| e.pubkey)
        {
            tags.push(Tag::parse(["p", &author.to_hex()])?);
        }
        self.seal_event(community, channel, Kind::GroupDeleteEvent, tags, "")
            .await
            .map(drop)
    }

    /// My list (10009) from my relay, then every community in it. One
    /// unreachable instance doesn't stop the others.
    pub(crate) async fn sync_communities(&self) -> Result<()> {
        let relay = self.account().relay.clone();
        // My lists: communities (10009) and blocks (10000), kept in sync between devices.
        let me = Filter::new().author(self.account().pubkey);
        // And my presence setting (spec § 12).
        let presence = me
            .clone()
            .kind(Kind::ApplicationSpecificData)
            .identifier("chaton/presence");
        let mut mine = [Kind::SimpleGroups, Kind::MuteList]
            .map(|k| me.clone().kind(k))
            .to_vec();
        mine.push(presence);
        self.client
            .fetch_events(ReqTarget::single(
                &relay,
                mine.iter().cloned().map(|f| f.limit(1)),
            ))
            .timeout(TIMEOUT)
            .await?;
        drop(self.load_presence().await);
        self.resubscribe(
            SubscriptionId::new("communities"),
            &relay,
            mine.into_iter()
                .map(|f| f.since(Timestamp::now()))
                .collect(),
        )
        .await?;
        for (id, relay) in self.group_list().await? {
            // ponytail: errors dropped; surface "instance unreachable" in the UI later.
            let _ = self.sync_community(&id, &relay).await;
        }
        Ok(())
    }

    /// Fetches the state and new messages of a community, then subscribes to it.
    /// Called again when its channels change, to follow the new ones.
    pub(crate) async fn sync_community(&self, id: &str, relay: &str) -> Result<()> {
        let (channels, pending) = self.catch_up(id, relay).await?;
        let key = self.relay_key(relay).await?;
        let mut groups = channels.clone();
        groups.push(id.to_string());
        let state = Filter::new()
            .author(key)
            .kinds(STATE_KINDS)
            .identifiers(groups.clone());
        // Changes of the MLS groups (spec § 13).
        let mls = Filter::new()
            .kinds([mls::COMMIT, mls::GROUP_INFO])
            .custom_tags(SingleLetterTag::LOWERCASE_H, groups.clone())
            .since(Timestamp::now());
        let mut filters = vec![state, mls];
        if !channels.is_empty() {
            // Who types (ephemeral, nothing to catch up on).
            filters.push(
                Filter::new()
                    .kind(crate::typing::TYPING)
                    .custom_tags(SingleLetterTag::LOWERCASE_H, channels.clone()),
            );
            let live = Filter::new()
                .kinds(CHAT_KINDS)
                .custom_tags(SingleLetterTag::LOWERCASE_H, channels);
            filters.push(live.since(Timestamp::now()));
        }
        self.resubscribe(subscription(id), relay, filters).await?;
        self.sync_and_open(id, relay, pending).await
    }

    /// Brings `community`'s MLS groups in line, opening the 9011s of `pending`
    /// on the way; tells the app as if they came live.
    async fn sync_and_open(&self, id: &str, relay: &str, pending: Vec<Event>) -> Result<()> {
        let opened = self.sync_mls_with(id, relay, pending).await?;
        for ev in self.accept(id, relay, opened).await {
            if let Some(update) = self.message_update(&ev).await {
                drop(self.updates.send(update));
            }
        }
        Ok(())
    }

    /// The events inside `opened` that hold up (spec § 13, Messages), oldest
    /// first, stored. A deletion erases its targets from the store.
    pub(crate) async fn accept(
        &self,
        community: &str,
        relay: &str,
        mut opened: Vec<mls::Opened>,
    ) -> Vec<Event> {
        let Ok(audiences) = self.audiences(community, relay).await else {
            return Vec::new();
        };
        let private: HashSet<String> = audiences
            .into_iter()
            .map(|a| a.group)
            .filter(|g| g != community)
            .collect();
        opened.sort_by_key(|o| o.envelope.created_at);
        let mut out = Vec::new();
        for o in opened {
            let Some(ev) = self.allowed(community, &private, &o).await else {
                continue;
            };
            if self.store(&ev).await.is_ok() {
                out.push(ev);
            }
        }
        out
    }

    /// Keeps an accepted event; a deletion erases what it targets.
    async fn store(&self, ev: &Event) -> Result<()> {
        let db = self.client.database();
        if ev.kind == Kind::GroupDeleteEvent {
            let gone = tag_values(ev, "e").filter_map(|id| EventId::from_hex(id).ok());
            db.delete(Filter::new().ids(gone)).await?;
        }
        db.save_event(ev).await?;
        Ok(())
    }

    /// The event inside `o`, if it holds up: mine are held to the same rules.
    async fn allowed(
        &self,
        community: &str,
        private: &HashSet<String>,
        o: &mls::Opened,
    ) -> Option<Event> {
        let channel = tag_values(&o.envelope, "h").next()?;
        let group = match private.contains(channel) {
            true => channel,
            false => community,
        };
        let ev = inner(o, group)?;
        let key = self.cached_relay_key(&self.relay_of(community).await.ok()?)?;
        let (policy, can) = self
            .perms_in(key, community, channel, ev.pubkey)
            .await
            .ok()?;
        let db = self.client.database();
        // In this channel's store: what a reaction or deletion targets.
        let target = |id: &str| {
            let id = EventId::from_hex(id).ok();
            async move {
                let t = db.event_by_id(&id?).await.ok()??;
                let here = tag_values(&t, "h").next() == Some(channel);
                here.then_some(t)
            }
        };
        let allowed = match ev.kind {
            Kind::ChatMessage => {
                let edits = match edit_of(&ev) {
                    // An edit: of my own message, here, not of an edit.
                    Some(id) => target(&id.to_hex()).await.is_some_and(|t| {
                        t.kind == Kind::ChatMessage
                            && t.pubkey == ev.pubkey
                            && edit_of(&t).is_none()
                    }),
                    None => true,
                };
                let threads = match thread_of(&ev) {
                    // In the thread of a message here, itself in no thread.
                    Some(root) => target(&root.to_hex()).await.is_some_and(|t| {
                        t.kind == Kind::ChatMessage
                            && edit_of(&t).is_none()
                            && thread_of(&t).is_none()
                    }),
                    None => true,
                };
                edits
                    && threads
                    && tag_values(&ev, "mention").all(|r| mentionable(&policy, can, r))
                    && !self.automod_hides(key, community, channel, &ev, &can).await
            }
            Kind::Reaction => {
                let to = target(tag_values(&ev, "e").next()?).await?;
                let again = Filter::new()
                    .kind(Kind::Reaction)
                    .author(ev.pubkey)
                    .event(to.id);
                (1..=MAX_REACTION).contains(&ev.content.len())
                    && to.kind == Kind::ChatMessage
                    && !db
                        .query(again)
                        .await
                        .ok()?
                        .iter()
                        .any(|r| r.content == ev.content)
            }
            Kind::GroupDeleteEvent => {
                let mut ok = true;
                for id in tag_values(&ev, "e") {
                    ok &= target(id).await.is_some_and(|t| {
                        matches!(t.kind, Kind::ChatMessage | Kind::Reaction)
                            && (t.pubkey == ev.pubkey || can.has("manage_messages"))
                    });
                }
                ok
            }
            k if k == crate::calendar::RSVP => {
                // On an event here (spec § 9, Réponse à un événement).
                let to = target(tag_values(&ev, "e").next()?).await?;
                to.kind == Kind::ChatMessage
                    && crate::calendar::Schedule::of(&to).is_some()
                    && crate::calendar::Schedule::answers(&ev, &to.id)
            }
            k if k == crate::poll::VOTE => {
                // On a poll here, by its rules (spec § 9, Vote).
                let to = target(tag_values(&ev, "e").next()?).await?;
                to.kind == Kind::ChatMessage
                    && crate::poll::Poll::of(&to).is_some_and(|p| p.choice(&ev).is_some())
            }
            _ => can.has("manage_messages") && tag_values(&ev, "e").count() <= MAX_PINS,
        };
        allowed.then_some(ev)
    }

    /// `pk`'s permissions in `channel` of `community` (spec § 9), with the community's roles.
    async fn perms_in(
        &self,
        key: PublicKey,
        community: &str,
        channel: &str,
        pk: PublicKey,
    ) -> Result<(Policy, perms::Perms)> {
        let policy = self.policy(key, community).await?;
        let roles = self
            .state(key, Kind::GroupAdmins, community)
            .await?
            .and_then(|ev| admins(&ev).remove(&pk))
            .unwrap_or_default();
        let now = Timestamp::now().as_secs();
        let timeout = self
            .state(key, Kind::GroupMembers, community)
            .await?
            .and_then(|ev| timeouts(&ev, now).remove(&pk))
            .unwrap_or_default();
        let overrides = self
            .metadata(key, channel)
            .await?
            .map(|m| m.overrides)
            .unwrap_or_default();
        let hex = pk.to_hex();
        let m = perms::Member {
            pubkey: &hex,
            roles: &roles,
            timeout,
        };
        let can = policy.effective(&m, Some(&overrides), now);
        Ok((policy, can))
    }

    /// The MLS group of `channel` (spec § 13, Groupes): its own if private,
    /// else its community's.
    pub(crate) async fn group_of(
        &self,
        community: &str,
        relay: &str,
        channel: &str,
    ) -> Result<String> {
        let audiences = self.audiences(community, relay).await?;
        let private = audiences.iter().any(|a| a.group == channel);
        Ok(if private { channel } else { community }.to_string())
    }

    /// Signs `kind` for `channel`, encrypts it in the channel's MLS group and
    /// sends it in a 9011 (spec § 13, Messages). Returns it, kept locally.
    async fn seal_event<I>(
        &self,
        community: &str,
        channel: &str,
        kind: Kind,
        tags: I,
        content: &str,
    ) -> Result<Event>
    where
        I: IntoIterator<Item = Tag>,
    {
        let mut all = vec![Tag::parse(["h", channel])?];
        all.extend(tags);
        self.send_sealed(community, channel, event::builder(kind, all, content)?)
            .await
    }

    /// A message automod keeps from me (spec § 9, Automodération): it matches
    /// the list, and neither its author (`author` are their permissions) nor
    /// I may manage messages here.
    async fn automod_hides(
        &self,
        key: PublicKey,
        community: &str,
        channel: &str,
        ev: &Event,
        author: &perms::Perms,
    ) -> bool {
        let list = match self.metadata(key, community).await {
            Ok(Some(meta)) => meta.automod.unwrap_or_default(),
            _ => return false,
        };
        if ev.kind != Kind::ChatMessage
            || author.has("manage_messages")
            || !crate::automod::hits(&list, &ev.content)
        {
            return false;
        }
        let me = self.account().pubkey;
        !self
            .perms_in(key, community, channel, me)
            .await
            .is_ok_and(|(_, mine)| mine.has("manage_messages"))
    }

    /// `seal_event` for an event built (with its `h`) by the caller.
    async fn send_sealed(
        &self,
        community: &str,
        channel: &str,
        inner: EventBuilder,
    ) -> Result<Event> {
        let relay = self.relay_of(community).await?;
        let inner = inner.finalize(&self.keys)?;
        let key = self.relay_key(&relay).await?;
        let (_, can) = self.perms_in(key, community, channel, inner.pubkey).await?;
        if self
            .automod_hides(key, community, channel, &inner, &can)
            .await
        {
            return Err(Error::Automod);
        }
        let kind = inner.kind;
        let plain = inner.as_json().into_bytes();
        let group = self.group_of(community, &relay, channel).await?;
        let private: HashSet<String> = [group.clone()]
            .into_iter()
            .filter(|g| g == channel)
            .collect();
        let sealed = self.seal(community, &group, &plain).await?;
        let tags = [
            Tag::parse(["h", channel])?,
            Tag::parse(["k", &kind.as_u16().to_string()])?,
        ];
        let envelope = event::build(&self.keys, mls::MESSAGE, tags, &B64.encode(sealed))?;
        let mine = mls::Opened {
            envelope: envelope.clone(),
            group,
            sender: self.account().pubkey,
            plain,
        };
        let inner = self
            .allowed(community, &private, &mine)
            .await
            .ok_or_else(|| Error::Invalid("not allowed here".into()))?;
        self.publish_to(&relay, &envelope).await?;
        self.store(&inner).await?;
        Ok(inner)
    }

    /// Who should be in each MLS group of `community` (spec § 13, Groupes):
    /// its members, and for each private channel I see, those who may see it.
    pub(crate) async fn audiences(&self, community: &str, relay: &str) -> Result<Vec<Audience>> {
        let key = self.relay_key(relay).await?;
        let (Some(meta), Some(members)) = (
            self.metadata(key, community).await?,
            self.state(key, Kind::GroupMembers, community).await?,
        ) else {
            return Ok(Vec::new());
        };
        let roles = self
            .state(key, Kind::GroupAdmins, community)
            .await?
            .map(|ev| admins(&ev))
            .unwrap_or_default();
        let policy = self.policy(key, community).await?;
        let now = Timestamp::now().as_secs();
        let members: Vec<PublicKey> = tag_values(&members, "p")
            .filter_map(|p| PublicKey::from_hex(p).ok())
            .collect();
        let perms_of = |pk: &PublicKey, overrides: Option<&[Override]>| {
            let hex = pk.to_hex();
            let m = perms::Member {
                pubkey: &hex,
                roles: roles.get(pk).map(Vec::as_slice).unwrap_or_default(),
                timeout: 0,
            };
            policy.effective(&m, overrides, now)
        };
        let mut all = vec![Audience {
            group: community.into(),
            members: members.iter().copied().collect(),
            starters: members
                .iter()
                .filter(|pk| perms_of(pk, None).has("manage_community"))
                .copied()
                .collect(),
            welcome: None,
        }];
        let nobody = perms::Member::default();
        for child in meta.children {
            // Not served: a private channel I can't see.
            let Some(m) = self.metadata(key, &child).await? else {
                continue;
            };
            if policy
                .effective(&nobody, Some(&m.overrides), now)
                .has("view_channel")
            {
                continue; // public: the community's group
            }
            all.push(Audience {
                group: child,
                members: members
                    .iter()
                    .filter(|pk| perms_of(pk, Some(&m.overrides)).has("view_channel"))
                    .copied()
                    .collect(),
                starters: members
                    .iter()
                    .filter(|pk| {
                        let can = perms_of(pk, Some(&m.overrides));
                        can.has("manage_channels") || can.has("manage_roles")
                    })
                    .copied()
                    .collect(),
                welcome: None,
            });
        }
        Ok(all)
    }

    /// Fetches community `id`'s state and the history of each channel I may
    /// see since its newest stored message; returns its channel ids, and the
    /// 9011s fetched, to open.
    async fn catch_up(&self, id: &str, relay: &str) -> Result<(Vec<String>, Vec<Event>)> {
        self.ensure_relay(relay).await?;
        let key = self.relay_key(relay).await?;
        let answered = !self.fetch_state(relay, &[id.to_string()]).await?.is_empty();
        let channels = match self.metadata(key, id).await? {
            Some(meta) => meta.children,
            None => Vec::new(),
        };
        let seen = self.fetch_state(relay, &channels).await?;
        if answered {
            // The relay only serves the state of channels I may see (spec § 9, Salons
            // privés): one it withheld was closed to me, forget what I had of it.
            for gone in channels.iter().filter(|c| !seen.contains(*c)) {
                let stale = Filter::new()
                    .author(key)
                    .kind(Kind::GroupMetadata)
                    .identifier(gone);
                self.client.database().delete(stale).await?;
            }
        }

        // Each channel I may see, since its newest stored message: one just
        // opened to me (spec § 9, Salons privés) comes whole.
        // ponytail: one REQ per channel; batch the ones with history if communities grow big.
        let mut sealed = Vec::new();
        for channel in channels.iter().filter(|c| seen.contains(*c)) {
            let chat = Filter::new()
                .kinds(CHAT_KINDS)
                .custom_tag(SingleLetterTag::LOWERCASE_H, channel);
            let stored = self.client.database().query(chat.clone().limit(1)).await?;
            let history = match stored.iter().map(|e| e.created_at).max() {
                Some(last) => chat.since(last),
                None => chat,
            };
            let fetched = history.clone().kind(mls::MESSAGE);
            backfill(history, |f| async move {
                let events = self
                    .client
                    .fetch_events(ReqTarget::single(relay, [f]))
                    .timeout(TIMEOUT)
                    .await?;
                Ok(events.into_iter().collect())
            })
            .await?;
            sealed.extend(self.client.database().query(fetched).await?);
        }
        Ok((channels, sealed))
    }

    /// Replaces the subscription `id`: nostr-sdk refuses an id already in use
    /// (and only says so per relay), so the old one is closed first.
    pub(crate) async fn resubscribe(
        &self,
        id: SubscriptionId,
        relay: &str,
        filters: Vec<Filter>,
    ) -> Result<()> {
        let _guard = self.resubscribing.lock().await;
        let _ = self.client.unsubscribe(&id).await;
        let out = self
            .client
            .subscribe(ReqTarget::single(relay, filters))
            .with_id(id)
            .await?;
        if out.success.is_empty() {
            return Err(Error::NotDelivered(format!("{:?}", out.failed)));
        }
        Ok(())
    }

    /// What a received event changes, if anything. `None` for events of other kinds.
    pub(crate) async fn community_update(&self, ev: &Event) -> Option<Update> {
        if ev.kind == mls::MESSAGE {
            let (community, _, _) = self.home(tag_values(ev, "h").next()?).await?;
            let relay = self.relay_of(&community).await.ok()?;
            let sealed = self.open_message(&community, ev).await.ok()?;
            let opened = self.accept(&community, &relay, sealed).await.pop()?;
            return self.message_update(&opened).await;
        }
        if SEALED_KINDS.contains(&ev.kind) {
            return self.message_update(ev).await; // in the clear, from before (spec § 13)
        }
        if ev.kind == Kind::MuteList && ev.pubkey == self.account().pubkey {
            return Some(Update::Blocks);
        }
        if ev.kind == Kind::ApplicationSpecificData && ev.pubkey == self.account().pubkey {
            self.load_presence().await.ok()?;
            return Some(Update::Status {
                status: self.my_status(),
            });
        }
        if ev.kind == Kind::SimpleGroups && ev.pubkey == self.account().pubkey {
            // Another device joined or left something.
            let _ = self.sync_communities().await;
            let _ = self.follow_presence(false).await;
            return Some(Update::Communities);
        }
        if ev.kind == mls::COMMIT || ev.kind == mls::GROUP_INFO {
            // A group changed: follow it (spec § 13).
            let group = tag_values(ev, "h").next()?;
            for (community, relay) in self.group_list().await.ok()? {
                let Some(key) = self.cached_relay_key(&relay) else {
                    continue;
                };
                let listed = self
                    .metadata(key, &community)
                    .await
                    .ok()
                    .flatten()
                    .is_some_and(|m| m.children.iter().any(|c| c == group));
                if community == group || listed {
                    drop(self.sync_mls(&community, &relay).await);
                    break;
                }
            }
            return None;
        }
        if !STATE_KINDS.contains(&ev.kind) || !self.is_relay_key(ev.pubkey) {
            return None;
        }
        if matches!(
            ev.kind,
            Kind::GroupMetadata | Kind::GroupAdmins | Kind::GroupRoles | Kind::GroupMembers
        ) {
            // Channels, roles or a channel's permissions changed: what I may see too.
            // Fetch the history of channels just opened to me; follow new channels.
            // Then who should be in each MLS group (spec § 13).
            let id = ev.tags.identifier()?;
            if let Some((community, relay)) = self.community_of(ev.pubkey, &id).await {
                let _ = match ev.kind {
                    Kind::GroupMetadata if community == id => {
                        self.sync_community(&community, &relay).await
                    }
                    Kind::GroupMembers => self.sync_mls(&community, &relay).await,
                    _ => match self.catch_up(&community, &relay).await {
                        Ok((_, pending)) => self.sync_and_open(&community, &relay, pending).await,
                        Err(e) => Err(e),
                    },
                };
            }
        }
        Some(Update::Communities)
    }

    /// What a message, reaction, deletion or pin list changes.
    async fn message_update(&self, ev: &Event) -> Option<Update> {
        if ev.kind == Kind::ChatMessage && edit_of(ev).is_some() {
            // Not a new message: its channel just reads again.
            return Some(Update::ChannelChanged {
                channel: tag_values(ev, "h").next()?.to_string(),
            });
        }
        if ev.kind == Kind::ChatMessage {
            if self.blocks().await.ok()?.keys.contains(&ev.pubkey) {
                return None;
            }
            let mut message = message(ev)?;
            let (mention, notify) = self.alerting(ev, &message.channel).await;
            message.mention = mention;
            return Some(Update::ChannelMessage { message, notify });
        }
        let channel = || Some(tag_values(ev, "h").next()?.to_string());
        if ev.kind == Kind::Reaction
            || ev.kind == crate::poll::VOTE
            || ev.kind == crate::calendar::RSVP
            || ev.kind == SET_PINS
            || (ev.kind == Kind::GroupDeleteEvent && tag_values(ev, "k").any(|k| k == "7"))
        {
            return Some(Update::ChannelChanged {
                channel: channel()?,
            });
        }
        if ev.kind == Kind::GroupDeleteEvent {
            return Some(Update::Deleted {
                channel: tag_values(ev, "h").next()?.to_string(),
                ids: tag_values(ev, "e")
                    .filter_map(|id| EventId::from_hex(id).ok())
                    .collect(),
            });
        }
        None
    }

    /// The community of group `id` (itself, or the one listing it), with its relay.
    async fn community_of(&self, key: PublicKey, id: &str) -> Option<(String, String)> {
        for (community, relay) in self.group_list().await.ok()? {
            let listed = self
                .metadata(key, &community)
                .await
                .ok()
                .flatten()
                .is_some_and(|m| m.children.iter().any(|c| c == id));
            if community == id || listed {
                return Some((community, relay));
            }
        }
        None
    }

    async fn community(&self, id: &str) -> Result<Option<Community>> {
        let relay = self.relay_of(id).await?;
        let Some(key) = self.cached_relay_key(&relay) else {
            return Ok(None); // never synced: unknown relay key
        };
        let Some(meta) = self.metadata(key, id).await? else {
            return Ok(None);
        };
        let me = self.account().pubkey;
        let member = self
            .state(key, Kind::GroupMembers, id)
            .await?
            .is_some_and(|ev| tag_values(&ev, "p").any(|p| p == me.to_hex()));
        if !member {
            return Ok(None);
        }
        let roles = self
            .state(key, Kind::GroupAdmins, id)
            .await?
            .and_then(|ev| admins(&ev).remove(&me))
            .unwrap_or_default();
        let policy = self.policy(key, id).await?;
        let me_hex = me.to_hex();
        let now = Timestamp::now().as_secs();
        let timeout = self
            .state(key, Kind::GroupMembers, id)
            .await?
            .and_then(|ev| timeouts(&ev, now).remove(&me))
            .unwrap_or_default();
        let mine = perms::Member {
            pubkey: &me_hex,
            roles: &roles,
            timeout,
        };
        let nobody = perms::Member::default();
        let mut channels = Vec::new();
        for child in meta.children {
            if let Some(m) = self.metadata(key, &child).await? {
                let perms = policy.effective(&mine, Some(&m.overrides), now);
                if !perms.has("view_channel") {
                    continue; // a private channel I can't see
                }
                let present = match m.voice {
                    true => {
                        self.state(key, Kind::GroupLivekitParticipants, &child)
                            .await?
                    }
                    false => None,
                };
                let list = |name| {
                    present
                        .as_ref()
                        .map(|ev| tag_keys(ev, name))
                        .unwrap_or_default()
                };
                let category = meta
                    .placement
                    .get(&child)
                    .filter(|c| meta.categories.iter().any(|k| k.id == **c))
                    .cloned();
                let (unread, mentions) = match m.voice {
                    true => (false, 0),
                    false => self.unread(&child, &roles).await?,
                };
                channels.push(Channel {
                    unread,
                    mentions,
                    id: child,
                    name: m.name,
                    voice: m.voice,
                    forum: m.forum,
                    participants: list("participant"),
                    muted: list("muted"),
                    deafened: list("deafened"),
                    perms: perms.names(),
                    private: !policy
                        .effective(&nobody, Some(&m.overrides), now)
                        .has("view_channel"),
                    overrides: override_views(&m.overrides),
                    category,
                    topic: m.about,
                    slowmode: m.slowmode,
                    user_limit: m.user_limit,
                });
            }
        }
        // Shown only if hosted by the community's instance (spec § 10).
        let picture = meta
            .picture
            .filter(|url| media::allowed(url, &[host_of(&relay)]).is_some());
        let banner = meta
            .banner
            .filter(|url| media::allowed(url, &[host_of(&relay)]).is_some());
        // Valid names, images on its instance; the first of a name counts.
        let mut emoji: Vec<Emoji> = Vec::new();
        for e in meta.emoji {
            if emoji_name_ok(&e.name)
                && media::allowed(&e.url, &[host_of(&relay)]).is_some()
                && !emoji.iter().any(|x| x.name == e.name)
            {
                emoji.push(e);
            }
        }
        Ok(Some(Community {
            id: id.into(),
            relay,
            name: meta.name,
            picture,
            about: meta.about,
            banner,
            channels,
            categories: meta.categories,
            manageable_roles: policy.roles_below(&mine),
            timeout,
            all_roles: policy.roles.clone(),
            perms: policy.effective(&mine, None, now).names(),
            owner: meta.owner.and_then(|pk| PublicKey::from_hex(&pk).ok()),
            roles,
            notify: self.notify_level(id),
            emoji,
            rules_accepted: self.rules_accepted(id, meta.rules.as_deref()),
            rules: meta.rules,
            automod: meta.automod,
            listed: meta.directory.is_some(),
        }))
    }

    /// Whether `channel` has messages from others since I read it, and how
    /// many of them mention me (with my `roles` in its community).
    async fn unread(&self, channel: &str, roles: &[String]) -> Result<(bool, u32)> {
        let since = Timestamp::from(self.last_read(channel)? + 1);
        let in_channel = Filter::new().custom_tag(SingleLetterTag::LOWERCASE_H, channel);
        let db = self.client.database();
        let new = db
            .query(in_channel.clone().kind(Kind::ChatMessage).since(since))
            .await?;
        if new.is_empty() {
            return Ok((false, 0));
        }
        let deletions = db.query(in_channel.kind(Kind::GroupDeleteEvent)).await?;
        let gone: HashSet<&str> = deletions.iter().flat_map(|d| tag_values(d, "e")).collect();
        let blocked = self.blocks().await?.keys;
        let me = self.account().pubkey;
        // A thread counts only when it mentions me (spec § 9, Fil).
        let shown = new.iter().filter(|ev| {
            !blocked.contains(&ev.pubkey)
                && !gone.contains(ev.id.to_hex().as_str())
                && edit_of(ev).is_none()
                && (thread_of(ev).is_none() || mentions_me(ev, me, roles))
        });
        Ok(count_unread(shown, me, roles))
    }

    /// A message just received: does it mention me, and should it notify
    /// (my level for its community; not a late one from catching up)?
    async fn alerting(&self, ev: &Event, channel: &str) -> (bool, Option<String>) {
        let me = self.account().pubkey;
        if ev.pubkey == me {
            return (false, None);
        }
        let Some((community, key, meta)) = self.home(channel).await else {
            return (false, None);
        };
        let mention = mentions_me(ev, me, &self.my_roles(key, &community).await);
        let recent = ev.created_at.as_secs() + RECENT_SECS >= Timestamp::now().as_secs();
        let notify = recent
            && (mention || thread_of(ev).is_none())
            && match self.notify_level(&community) {
                NotifyLevel::All => true,
                NotifyLevel::Mentions => mention,
                NotifyLevel::None => false,
            };
        let name = match self.metadata(key, channel).await {
            Ok(Some(m)) => m.name,
            _ => String::new(),
        };
        (mention, notify.then(|| format!("#{name} · {}", meta.name)))
    }

    /// The community of `channel` among mine: its id, relay key and metadata.
    pub(crate) async fn home(&self, channel: &str) -> Option<(String, PublicKey, Metadata)> {
        for (community, relay) in self.group_list().await.ok()? {
            let Some(key) = self.cached_relay_key(&relay) else {
                continue;
            };
            if let Ok(Some(meta)) = self.metadata(key, &community).await
                && meta.children.iter().any(|c| c == channel)
            {
                return Some((community, key, meta));
            }
        }
        None
    }

    /// My role ids in `community`, by the relay's 39001.
    async fn my_roles(&self, key: PublicKey, community: &str) -> Vec<String> {
        match self.state(key, Kind::GroupAdmins, community).await {
            Ok(Some(ev)) => admins(&ev)
                .remove(&self.account().pubkey)
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    /// Builds, signs and publishes a group event to `relay`, and keeps it locally.
    pub(crate) async fn group_event<I>(
        &self,
        relay: &str,
        kind: Kind,
        group: &str,
        tags: I,
        content: &str,
    ) -> Result<Event>
    where
        I: IntoIterator<Item = Tag>,
    {
        let mut all = vec![Tag::parse(["h", group])?];
        all.extend(tags);
        let ev = event::build(&self.keys, kind, all, content)?;
        self.publish_to(relay, &ev).await?;
        Ok(ev)
    }

    /// Sends a community's 9002 with every setting, from its state read just
    /// before and changed by `edit` (spec § 9, Réglages), then syncs it.
    async fn edit_community(
        &self,
        community: &str,
        edit: impl FnOnce(&mut Metadata, &mut Policy),
    ) -> Result<()> {
        let relay = self.relay_of(community).await?;
        self.fetch_state(&relay, &[community.to_string()]).await?;
        let key = self.relay_key(&relay).await?;
        let mut meta = self
            .metadata(key, community)
            .await?
            .ok_or_else(|| Error::Server("community state not found".into()))?;
        let mut policy = self.policy(key, community).await?;
        edit(&mut meta, &mut policy);
        // Names, topic, pictures sealed with the metadata key (spec § 13).
        let mk = self.meta_key(community).await?;
        let seal = |v: &str| meta::seal_with(mk.as_ref(), v);
        let mut tags = vec![Tag::parse(["name", &seal(&meta.name)?])?];
        for (k, v) in [
            ("picture", &meta.picture),
            ("about", &meta.about),
            ("banner", &meta.banner),
            ("rules", &meta.rules),
            ("automod", &meta.automod),
        ] {
            if let Some(v) = v {
                tags.push(Tag::parse([k, &seal(v)?])?);
            }
        }
        for child in &meta.children {
            match meta.placement.get(child) {
                Some(category) => tags.push(Tag::parse(["child", child, category])?),
                None => tags.push(Tag::parse(["child", child])?),
            }
        }
        for c in &meta.categories {
            tags.push(Tag::parse(["category", &c.id, &seal(&c.name)?])?);
        }
        for e in &meta.emoji {
            tags.push(Tag::parse(["emoji", &seal(&e.name)?, &seal(&e.url)?])?);
        }
        // In clear, from the names just opened (spec § 9, Annuaire).
        if let Some(invite) = &meta.directory {
            let about = meta.about.as_deref().unwrap_or_default();
            tags.push(Tag::parse([
                "directory",
                clip(&meta.name, 64),
                clip(about, 500),
                invite,
            ])?);
        }
        tags.push(Tag::parse(["owner", &policy.owner])?);
        for r in &policy.roles {
            let name = seal(&r.name)?;
            let mut tag = vec!["role", &r.id, &name, &r.color];
            tag.extend(r.attrs.iter().map(String::as_str));
            tags.push(Tag::parse(tag)?);
        }
        // Two edits in the same second could otherwise make the same event
        // twice, and the relay drops the second.
        let last = Filter::new()
            .kind(Kind::GroupEditMetadata)
            .custom_tag(SingleLetterTag::LOWERCASE_H, community);
        let at = self.after_mine(last).await?;
        tags.insert(0, Tag::parse(["h", community])?);
        let ev = event::builder(Kind::GroupEditMetadata, tags, "")?
            .custom_created_at(at)
            .finalize(&self.keys)?;
        self.publish_to(&relay, &ev).await?;
        self.sync_community(community, &relay).await
    }

    async fn publish_to(&self, relay: &str, ev: &Event) -> Result<()> {
        let out = self.client.send_event(ev).to([relay]).await?;
        if out.success.is_empty() {
            let reasons: Vec<String> = out.failed.into_values().collect();
            return Err(Error::NotDelivered(reasons.join("; ")));
        }
        self.client.database().save_event(ev).await?;
        Ok(())
    }

    pub(crate) async fn ensure_relay(&self, relay: &str) -> Result<()> {
        self.client.add_relay(relay).await?;
        self.client.connect_relay(relay).await?;
        Ok(())
    }

    /// Fetches the relay-signed state of `groups` into the local store.
    /// Fetches the relay-signed state of `groups`; returns the ids it served.
    async fn fetch_state(&self, relay: &str, groups: &[String]) -> Result<Vec<String>> {
        if groups.is_empty() {
            return Ok(Vec::new());
        }
        let key = self.relay_key(relay).await?;
        let filter = Filter::new()
            .author(key)
            .kinds(STATE_KINDS)
            .identifiers(groups.iter().cloned());
        let events = self
            .client
            .fetch_events(ReqTarget::single(relay, [filter]))
            .timeout(TIMEOUT)
            .await?;
        Ok(events.iter().filter_map(|e| e.tags.identifier()).collect())
    }

    async fn state(&self, key: PublicKey, kind: Kind, group: &str) -> Result<Option<Event>> {
        let filter = Filter::new()
            .author(key)
            .kind(kind)
            .identifier(group)
            .limit(1);
        Ok(self.client.database().query(filter).await?.first().cloned())
    }

    /// Owner (39000) and roles (39003) of a community; the default roles if it has none.
    async fn policy(&self, key: PublicKey, community: &str) -> Result<Policy> {
        Ok(Policy {
            owner: self
                .metadata(key, community)
                .await?
                .and_then(|m| m.owner)
                .unwrap_or_default(),
            roles: {
                let mut roles = self
                    .state(key, Kind::GroupRoles, community)
                    .await?
                    .and_then(|ev| perms::parse_roles(ev.tags.iter().map(|t| t.as_slice())))
                    .unwrap_or_else(perms::default_roles);
                for r in &mut roles {
                    r.name = self.reveal(&r.name).await;
                }
                roles
            },
        })
    }

    /// A group's 39000, its names, topic and pictures opened (spec § 13).
    async fn metadata(&self, key: PublicKey, group: &str) -> Result<Option<Metadata>> {
        let Some(ev) = self.state(key, Kind::GroupMetadata, group).await? else {
            return Ok(None);
        };
        let mut m = metadata(&ev);
        drop(self.listed().await);
        let keys = self.meta_keys();
        let open = |v: &mut String| *v = meta::reveal(&keys, v);
        open(&mut m.name);
        [
            &mut m.picture,
            &mut m.about,
            &mut m.banner,
            &mut m.rules,
            &mut m.automod,
        ]
        .into_iter()
        .flatten()
        .for_each(open);
        m.categories.iter_mut().for_each(|c| open(&mut c.name));
        for e in &mut m.emoji {
            open(&mut e.name);
            open(&mut e.url);
        }
        Ok(Some(m))
    }

    /// The relay key from NIP-11 `self`, fetched once per relay.
    // ponytail: in memory only; persist it (pinning) if relays start rotating keys.
    async fn relay_key(&self, relay: &str) -> Result<PublicKey> {
        if let Some(key) = self.cached_relay_key(relay) {
            return Ok(key);
        }
        #[derive(Deserialize)]
        struct Info {
            #[serde(rename = "self")]
            key: Option<PublicKey>,
        }
        let url = relay.replacen("ws", "http", 1); // ws→http, wss→https
        let info: Info = http()
            .get(url)
            .header("Accept", "application/nostr+json")
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let key = info
            .key
            .ok_or_else(|| Error::Server(format!("{relay} has no relay key (NIP-11 self)")))?;
        if let Ok(mut keys) = self.relay_keys.lock() {
            keys.insert(relay.to_string(), key);
        }
        Ok(key)
    }

    fn cached_relay_key(&self, relay: &str) -> Option<PublicKey> {
        self.relay_keys.lock().ok()?.get(relay).copied()
    }

    fn is_relay_key(&self, pubkey: PublicKey) -> bool {
        self.relay_keys
            .lock()
            .is_ok_and(|keys| keys.values().any(|k| *k == pubkey))
    }

    pub(crate) async fn relay_of(&self, community: &str) -> Result<String> {
        self.group_list()
            .await?
            .into_iter()
            .find(|(id, _)| id == community)
            .map(|(_, relay)| relay)
            .ok_or(Error::NotFound)
    }

    /// Relays of my communities (for the auto-download rule, spec § 10).
    pub(crate) async fn communities_relays(&self) -> Result<Vec<String>> {
        Ok(self
            .group_list()
            .await?
            .into_iter()
            .map(|(_, relay)| relay)
            .collect())
    }

    /// My communities, `(id, relay)`, from my latest 10009.
    pub(crate) async fn group_list(&self) -> Result<Vec<(String, String)>> {
        Ok(self
            .listed()
            .await?
            .into_iter()
            .map(|l| (l.id, l.relay))
            .collect())
    }

    /// My communities and their metadata keys, from my latest 10009: its
    /// private part (spec § 13), and its public tags from before.
    pub(crate) async fn listed(&self) -> Result<Vec<Listed>> {
        let Some(ev) = self.list_event().await? else {
            return Ok(Vec::new());
        };
        let poisoned = |_| Error::Invalid("lock poisoned".into());
        if let Some((id, listed)) = self.listed.lock().map_err(poisoned)?.as_ref()
            && *id == ev.id
        {
            return Ok(listed.clone());
        }
        let mut all = groups(ev.tags.iter().map(|t| t.as_slice()));
        if !ev.content.is_empty() {
            let json = nip44::decrypt(self.keys.secret_key(), &ev.pubkey, &ev.content)?;
            let private: Vec<Vec<String>> = serde_json::from_str(&json)?;
            for l in groups(private.iter().map(Vec::as_slice)) {
                all.retain(|x| x.id != l.id);
                all.push(l);
            }
        }
        *self.listed.lock().map_err(poisoned)? = Some((ev.id, all.clone()));
        Ok(all)
    }

    /// The metadata keys I have, as last read from my 10009.
    pub(crate) fn meta_keys(&self) -> Vec<meta::Key> {
        match self.listed.lock() {
            Ok(l) => l
                .iter()
                .flat_map(|(_, all)| all.iter().filter_map(|l| l.key))
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    async fn meta_key(&self, community: &str) -> Result<Option<meta::Key>> {
        let listed = self.listed().await?.into_iter().find(|l| l.id == community);
        Ok(listed.and_then(|l| l.key))
    }

    /// `value` opened with one of my metadata keys, or as is.
    async fn reveal(&self, value: &str) -> String {
        drop(self.listed().await);
        meta::reveal(&self.meta_keys(), value)
    }

    async fn list_event(&self) -> Result<Option<Event>> {
        let filter = Filter::new()
            .author(self.account().pubkey)
            .kind(Kind::SimpleGroups)
            .limit(1);
        Ok(self.client.database().query(filter).await?.first().cloned())
    }

    /// Adds community `id` to my list, with its metadata key if I have one.
    async fn add_to_list(&self, id: &str, relay: &str, key: Option<meta::Key>) -> Result<()> {
        let mut list = self.listed().await?;
        match list.iter_mut().find(|l| l.id == id) {
            Some(l) if l.key.is_some() || key.is_none() => return Ok(()),
            Some(l) => l.key = key,
            None => list.push(Listed {
                id: id.into(),
                relay: relay.into(),
                key,
            }),
        }
        self.publish_list(&list).await
    }

    /// My 10009, all in its private part (NIP-51): who sees it doesn't learn
    /// my communities, nor their keys (spec § 13).
    async fn publish_list(&self, list: &[Listed]) -> Result<()> {
        let private: Vec<Vec<String>> = list
            .iter()
            .map(|l| {
                let mut tag = vec!["group".to_string(), l.id.clone(), l.relay.clone()];
                tag.extend(l.key.as_ref().map(meta::encode));
                tag
            })
            .collect();
        let content = nip44::encrypt(
            self.keys.secret_key(),
            &self.keys.public_key(),
            serde_json::to_string(&private)?,
            nip44::Version::V2,
        )?;
        // Replaceable: same second = lowest id wins, so always move forward.
        let mut at = Timestamp::now();
        if let Some(last) = self.list_event().await? {
            at = at.max(last.created_at + 1);
        }
        let ev = event::builder(Kind::SimpleGroups, [], &content)?
            .custom_created_at(at)
            .finalize(&self.keys)?;
        self.publish_to(&self.account().relay, &ev).await?;
        // My communities changed: follow and tell who is there now (spec § 12).
        drop(self.follow_presence(false).await);
        drop(self.beat(true).await);
        Ok(())
    }
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Metadata {
    name: String,
    picture: Option<String>,
    about: Option<String>,
    banner: Option<String>,
    children: Vec<String>,
    /// Channel → category id (communities).
    placement: HashMap<String, String>,
    categories: Vec<Category>,
    voice: bool,
    forum: bool,
    owner: Option<String>,
    slowmode: u32,
    user_limit: u32,
    /// A channel's allow and deny tags.
    overrides: Vec<Override>,
    emoji: Vec<Emoji>,
    rules: Option<String>,
    automod: Option<String>,
    /// The invite of its directory listing.
    directory: Option<String>,
}

/// `s` cut to `max` bytes at most, on a character boundary.
fn clip(s: &str, max: usize) -> &str {
    let mut end = s.len().min(max);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn metadata(ev: &Event) -> Metadata {
    let mut meta = Metadata {
        overrides: perms::parse_overrides(ev.tags.iter().map(|t| t.as_slice())),
        ..Default::default()
    };
    for tag in ev.tags.iter() {
        match tag.as_slice() {
            [k, v, ..] if k == "name" => meta.name = v.clone(),
            [k, v, ..] if k == "picture" => meta.picture = Some(v.clone()),
            [k, v, ..] if k == "about" => meta.about = Some(v.clone()),
            [k, v, ..] if k == "banner" => meta.banner = Some(v.clone()),
            [k, v, ..] if k == "rules" => meta.rules = Some(v.clone()),
            [k, v, ..] if k == "automod" => meta.automod = Some(v.clone()),
            [k, _, _, v, ..] if k == "directory" => meta.directory = Some(v.clone()),
            [k, v, rest @ ..] if k == "child" => {
                meta.children.push(v.clone());
                if let Some(category) = rest.first().filter(|c| !c.is_empty()) {
                    meta.placement.insert(v.clone(), category.clone());
                }
            }
            [k, id, name, ..] if k == "category" => meta.categories.push(Category {
                id: id.clone(),
                name: name.clone(),
            }),
            [k, v, ..] if k == "slowmode" => meta.slowmode = v.parse().unwrap_or(0),
            [k, v, ..] if k == "user_limit" => meta.user_limit = v.parse().unwrap_or(0),
            [k, ..] if k == "livekit" => meta.voice = true,
            [k, ..] if k == "forum" => meta.forum = true,
            [k, v, ..] if k == "owner" => meta.owner = Some(v.clone()),
            [k, name, url, ..] if k == "emoji" => meta.emoji.push(Emoji {
                name: name.clone(),
                url: url.clone(),
            }),
            _ => {}
        }
    }
    meta
}

/// Roles per key, from a 39001.
fn admins(ev: &Event) -> HashMap<PublicKey, Vec<String>> {
    ev.tags
        .iter()
        .filter_map(|tag| match tag.as_slice() {
            [k, pk, roles @ ..] if k == "p" => {
                Some((PublicKey::from_hex(pk).ok()?, roles.to_vec()))
            }
            _ => None,
        })
        .collect()
}

/// Keys of a 39004's `name` tags (`participant`, `muted`, `deafened`), each once.
fn tag_keys(ev: &Event, name: &str) -> Vec<PublicKey> {
    let mut all: Vec<PublicKey> = tag_values(ev, name)
        .filter_map(|pk| PublicKey::from_hex(pk).ok())
        .collect();
    all.sort();
    all.dedup();
    all
}

/// One community of my 10009: its id, relay, and metadata key if I have it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Listed {
    pub id: String,
    pub relay: String,
    pub key: Option<meta::Key>,
}

/// The `group` tags of a 10009: `["group", id, relay, key?]`.
fn groups<'a>(tags: impl Iterator<Item = &'a [String]>) -> Vec<Listed> {
    tags.filter_map(|tag| match tag {
        [k, id, relay, rest @ ..] if k == "group" && is_id(id) => Some(Listed {
            id: id.clone(),
            relay: relay.clone(),
            key: rest.first().and_then(|k| meta::decode(k)),
        }),
        _ => None,
    })
    .collect()
}

fn message(ev: &Event) -> Option<ChannelMessage> {
    Some(ChannelMessage {
        id: ev.id,
        channel: tag_values(ev, "h").next()?.to_string(),
        author: ev.pubkey,
        text: ev.content.clone(),
        created_at: ev.created_at,
        attachment: ev.tags.iter().find_map(Attachment::from_imeta),
        reply_to: ev.tags.iter().find_map(|t| match t.as_slice() {
            [q, id, _, author, ..] if q == "q" => Some(ReplyTo {
                id: EventId::from_hex(id).ok()?,
                author: PublicKey::from_hex(author).ok()?,
            }),
            _ => None,
        }),
        reactions: Vec::new(),
        pinned: false,
        mentions: mentions_of(ev),
        mention: false,
        edited: None,
        preview: crate::preview::Preview::from_tags(ev.tags.iter(), &ev.content),
        thread: thread_of(ev),
        subject: tag_values(ev, "subject")
            .next()
            .map(|t| clip(t.trim(), MAX_SUBJECT).to_string())
            .filter(|t| !t.is_empty()),
        replies: 0,
        last_reply: None,
        poll: crate::poll::Poll::of(ev),
        schedule: crate::calendar::Schedule::of(ev),
        automod: false,
    })
}

/// The root of the thread `ev` is in (spec § 9, Fil), if any.
pub(crate) fn thread_of(ev: &Event) -> Option<EventId> {
    EventId::from_hex(tag_values(ev, "thread").next()?).ok()
}

/// The message `ev` edits (spec § 9, Modification), if it's an edit.
pub(crate) fn edit_of(ev: &Event) -> Option<EventId> {
    EventId::from_hex(tag_values(ev, "edit").next()?).ok()
}

/// Who `ev` mentions: keys (hex), role ids, `everyone`.
fn mentions_of(ev: &Event) -> Vec<String> {
    ev.tags
        .iter()
        .filter_map(|t| match t.as_slice() {
            [k, v, ..] if k == "p" || k == "mention" => Some(v.clone()),
            _ => None,
        })
        .collect()
}

/// The event in a 9011 opened in `group`, if the envelope vouches for it
/// (spec § 13, Messages): valid, by the envelope's author who is also the MLS
/// sender, of kind `k`, in its channel, from about the same time.
fn inner(o: &mls::Opened, group: &str) -> Option<Event> {
    let env = &o.envelope;
    let ev: Event = serde_json::from_slice(&o.plain).ok()?;
    let sound = ev.verify().is_ok()
        && ev.pubkey == env.pubkey
        && ev.pubkey == o.sender
        && o.group == group
        && SEALED_KINDS.contains(&ev.kind)
        && tag_values(env, "k").next() == Some(ev.kind.as_u16().to_string().as_str())
        && tag_values(&ev, "h").next() == tag_values(env, "h").next()
        && ev.created_at.as_secs().abs_diff(env.created_at.as_secs()) <= SEAL_SKEW_SECS;
    sound.then_some(ev)
}

/// `can` lets its holder mention role `id` (spec § 9, Messages): `everyone`
/// and roles without `mentionable` need `mention_everyone`.
fn mentionable(policy: &Policy, can: perms::Perms, id: &str) -> bool {
    policy.roles.iter().find(|r| r.id == id).is_some_and(|r| {
        can.has("mention_everyone")
            || (r.id != perms::EVERYONE && r.attrs.iter().any(|a| a == "mentionable"))
    })
}

/// `ev` mentions me: my key, `everyone`, or one of my roles (spec § 9, Messages).
fn mentions_me(ev: &Event, me: PublicKey, roles: &[String]) -> bool {
    let me = me.to_hex();
    ev.tags.iter().any(|t| match t.as_slice() {
        [k, v, ..] if k == "p" => *v == me,
        [k, v, ..] if k == "mention" => v == "everyone" || roles.contains(v),
        _ => false,
    })
}

/// Unread (any message from someone else) and how many mention me.
fn count_unread<'a>(
    messages: impl Iterator<Item = &'a Event>,
    me: PublicKey,
    roles: &[String],
) -> (bool, u32) {
    messages
        .filter(|ev| ev.pubkey != me)
        .fold((false, 0), |(_, n), ev| {
            (true, n + u32::from(mentions_me(ev, me, roles)))
        })
}

/// Reactions to one message, by emoji in the order they first came.
fn count_reactions<'a>(reactions: impl Iterator<Item = &'a Event>, me: PublicKey) -> Vec<Reaction> {
    let mut sorted: Vec<&Event> = reactions.collect();
    sorted.sort_by_key(|r| (r.created_at, r.id));
    let mut out: Vec<Reaction> = Vec::new();
    for r in sorted {
        match out.iter_mut().find(|x| x.emoji == r.content) {
            Some(x) => {
                x.count += 1;
                x.mine |= r.pubkey == me;
            }
            None => out.push(Reaction {
                emoji: r.content.clone(),
                count: 1,
                mine: r.pubkey == me,
            }),
        }
    }
    out
}

/// Messages not targeted by a deletion, oldest first (same second: id order).
fn visible<'a>(
    messages: impl Iterator<Item = &'a Event>,
    deletions: impl Iterator<Item = &'a Event>,
) -> Vec<ChannelMessage> {
    let deleted: HashSet<String> = deletions
        .flat_map(|d| tag_values(d, "e").map(str::to_string).collect::<Vec<_>>())
        .collect();
    let (edits, originals): (Vec<&Event>, Vec<&Event>) = messages
        .filter(|m| !deleted.contains(&m.id.to_hex()))
        .partition(|m| edit_of(m).is_some());
    let mut all: Vec<ChannelMessage> = originals.into_iter().filter_map(message).collect();
    for m in &mut all {
        // By its author only: the newest wins (spec § 9, Modification).
        let newest = edits
            .iter()
            .filter(|e| e.pubkey == m.author && edit_of(e) == Some(m.id))
            .max_by_key(|e| (e.created_at, e.id));
        if let Some(e) = newest {
            m.text.clone_from(&e.content);
            m.mentions = mentions_of(e);
            m.edited = Some(e.created_at);
            m.preview = m.preview.take().filter(|p| p.shows(&m.text));
        }
    }
    // A thread whose root is gone goes with it; a root counts its thread.
    let roots: HashSet<EventId> = all
        .iter()
        .filter(|m| m.thread.is_none())
        .map(|m| m.id)
        .collect();
    all.retain(|m| m.thread.is_none_or(|root| roots.contains(&root)));
    let mut threads: HashMap<EventId, (u32, Timestamp)> = HashMap::new();
    for m in all.iter().filter_map(|m| Some((m.thread?, m.created_at))) {
        let t = threads.entry(m.0).or_insert((0, m.1));
        *t = (t.0 + 1, t.1.max(m.1));
    }
    for m in &mut all {
        if let Some((n, last)) = threads.get(&m.id) {
            (m.replies, m.last_reply) = (*n, Some(*last));
        }
    }
    all.sort_by_key(|m| (m.created_at, m.id));
    all
}

pub(crate) fn tag_values<'a>(ev: &'a Event, name: &'a str) -> impl Iterator<Item = &'a str> {
    ev.tags.iter().filter_map(move |tag| match tag.as_slice() {
        [k, v, ..] if k == name => Some(v.as_str()),
        _ => None,
    })
}

fn subscription(community: &str) -> SubscriptionId {
    SubscriptionId::new(format!("community:{community}"))
}

pub(crate) fn random_id() -> Result<String> {
    link::random(ID_ALPHABET, ID_LEN)
}

fn is_id(s: &str) -> bool {
    s.len() == ID_LEN
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

pub(crate) fn host_of(relay: &str) -> &str {
    let rest = relay.split_once("://").map_or(relay, |(_, rest)| rest);
    rest.trim_end_matches('/')
}

#[cfg(test)]
mod tests {
    use super::*;
    use nostr_sdk::prelude::{EventBuilder, Keys};

    fn ev(keys: &Keys, kind: Kind, tags: &[&[&str]], at: u64) -> Event {
        EventBuilder::new(kind, "x")
            .tags(tags.iter().map(|t| Tag::parse(t.iter().copied()).unwrap()))
            .custom_created_at(Timestamp::from_secs(at))
            .finalize(keys)
            .unwrap()
    }

    #[test]
    fn the_newest_edit_by_its_author_wins() {
        let (alice, bob) = (Keys::generate(), Keys::generate());
        let text = |keys: &Keys, tags: &[&[&str]], at: u64, content: &str| {
            EventBuilder::new(Kind::ChatMessage, content)
                .tags(tags.iter().map(|t| Tag::parse(t.iter().copied()).unwrap()))
                .custom_created_at(Timestamp::from_secs(at))
                .finalize(keys)
                .unwrap()
        };
        let first = text(&alice, &[&["h", "c"]], 1, "helo");
        let id = first.id.to_hex();
        let edit = |keys: &Keys, at: u64, content: &str| {
            text(keys, &[&["h", "c"], &["edit", &id]], at, content)
        };
        let (old, new, forged) = (
            edit(&alice, 2, "hello"),
            edit(&alice, 3, "hello!"),
            edit(&bob, 4, "hacked"),
        );
        let shown = visible(
            [&first, &new, &old, &forged].into_iter(),
            std::iter::empty(),
        );
        assert_eq!(shown.len(), 1);
        assert_eq!(
            (shown[0].text.as_str(), shown[0].edited),
            ("hello!", Some(Timestamp::from_secs(3)))
        );
        let deletion = ev(
            &alice,
            Kind::GroupDeleteEvent,
            &[&["h", "c"], &["e", &id]],
            5,
        );
        assert!(visible([&first, &new].into_iter(), [&deletion].into_iter()).is_empty());
    }

    #[test]
    fn a_root_counts_its_thread_and_takes_it_along() {
        let (alice, bob) = (Keys::generate(), Keys::generate());
        let root = ev(&alice, Kind::ChatMessage, &[&["h", "c"]], 1);
        let id = root.id.to_hex();
        let first = ev(&bob, Kind::ChatMessage, &[&["h", "c"], &["thread", &id]], 2);
        let second = ev(
            &alice,
            Kind::ChatMessage,
            &[&["h", "c"], &["thread", &id]],
            5,
        );
        let shown = visible([&root, &first, &second].into_iter(), std::iter::empty());
        let r = shown.iter().find(|m| m.id == root.id).unwrap();
        assert_eq!(
            (r.replies, r.last_reply),
            (2, Some(Timestamp::from_secs(5)))
        );
        assert_eq!(
            shown.iter().filter(|m| m.thread == Some(root.id)).count(),
            2
        );
        let deletion = ev(
            &alice,
            Kind::GroupDeleteEvent,
            &[&["h", "c"], &["e", &id]],
            6,
        );
        assert!(
            visible(
                [&root, &first, &second].into_iter(),
                [&deletion].into_iter()
            )
            .is_empty()
        );
    }

    #[test]
    fn unread_counts_others_and_mentions_of_me() {
        let (me, bob) = (Keys::generate(), Keys::generate());
        let mine = me.public_key().to_hex();
        let roles = vec!["gardien".to_string()];
        let msgs = [
            ev(&bob, Kind::ChatMessage, &[&["h", "c"]], 1),
            ev(&bob, Kind::ChatMessage, &[&["h", "c"], &["p", &mine]], 2),
            ev(
                &bob,
                Kind::ChatMessage,
                &[&["h", "c"], &["mention", "everyone"]],
                3,
            ),
            ev(
                &bob,
                Kind::ChatMessage,
                &[&["h", "c"], &["mention", "gardien"]],
                4,
            ),
            ev(
                &bob,
                Kind::ChatMessage,
                &[&["h", "c"], &["mention", "moderator"]],
                5,
            ),
            ev(
                &bob,
                Kind::ChatMessage,
                &[&["h", "c"], &["p", &bob.public_key().to_hex()]],
                6,
            ),
            // Mine never count, even mentioning me.
            ev(&me, Kind::ChatMessage, &[&["h", "c"], &["p", &mine]], 7),
        ];
        let pk = me.public_key();
        assert_eq!(count_unread(msgs.iter(), pk, &roles), (true, 3));
        assert_eq!(count_unread(msgs[4..].iter(), pk, &roles), (true, 0));
        assert_eq!(count_unread(msgs[6..].iter(), pk, &roles), (false, 0));
        assert_eq!(count_unread(msgs[..0].iter(), pk, &roles), (false, 0));
        assert_eq!(
            message(&msgs[3]).unwrap().mentions,
            vec!["gardien".to_string()]
        );
    }

    #[test]
    fn a_sealed_event_needs_its_envelope_to_vouch_for_it() {
        let (alice, bob) = (Keys::generate(), Keys::generate());
        let sealed = |inner: &Event, env_by: &Keys, k: &str, sender: &Keys, group: &str| {
            let tags = [&["h", "s"][..], &["k", k]];
            mls::Opened {
                envelope: ev(env_by, mls::MESSAGE, &tags, inner.created_at.as_secs()),
                group: group.into(),
                sender: sender.public_key(),
                plain: inner.as_json().into_bytes(),
            }
        };
        let now = Timestamp::now().as_secs();
        let hi = ev(&alice, Kind::ChatMessage, &[&["h", "s"]], now);
        assert_eq!(
            inner(&sealed(&hi, &alice, "9", &alice, "c"), "c"),
            Some(hi.clone())
        );
        // Another author or MLS sender, another group, kind, channel or time.
        assert!(inner(&sealed(&hi, &bob, "9", &alice, "c"), "c").is_none());
        assert!(inner(&sealed(&hi, &alice, "9", &bob, "c"), "c").is_none());
        assert!(inner(&sealed(&hi, &alice, "9", &alice, "s"), "c").is_none());
        assert!(inner(&sealed(&hi, &alice, "7", &alice, "c"), "c").is_none());
        let elsewhere = ev(&alice, Kind::ChatMessage, &[&["h", "t"]], now);
        assert!(inner(&sealed(&elsewhere, &alice, "9", &alice, "c"), "c").is_none());
        let mut late = sealed(&hi, &alice, "9", &alice, "c");
        late.envelope = ev(&alice, mls::MESSAGE, &[&["h", "s"], &["k", "9"]], now + 601);
        assert!(inner(&late, "c").is_none());
        let note = ev(&alice, Kind::TextNote, &[&["h", "s"]], now);
        assert!(inner(&sealed(&note, &alice, "1", &alice, "c"), "c").is_none());
        let mut forged = sealed(&hi, &alice, "9", &alice, "c");
        forged.plain = hi.as_json().replace(&hi.content, "autre").into_bytes();
        assert!(inner(&forged, "c").is_none());
    }

    #[test]
    fn invite_round_trip() {
        let invite = Invite::parse(" chaton.example'k3j9x2m8q0aa/ab12cd34 ").unwrap();
        assert_eq!(invite.relay(), "wss://chaton.example");
        assert_eq!(invite.to_string(), "chaton.example'k3j9x2m8q0aa/AB12CD34");
        let key = meta::new_key().unwrap();
        let text = format!(
            "chaton.example'k3j9x2m8q0aa/AB12CD34#{}",
            meta::encode(&key)
        );
        let keyed = Invite::parse(&text).unwrap();
        assert_eq!((keyed.key, keyed.to_string()), (Some(key), text));
        let local = Invite::parse("localhost:8099'k3j9x2m8q0aa/AB12CD34").unwrap();
        assert_eq!(local.relay(), "ws://localhost:8099");
        assert_eq!(host_of("ws://localhost:8099/"), "localhost:8099");
        for bad in [
            "",
            "k3j9x2m8q0aa/AB12CD34",
            "chaton.example'k3j9x2/AB12CD34",
            "chaton.example'k3j9x2m8q0aa/AB12CD3",
            "chaton.example'k3j9x2m8q0aa/AB12CD3U",
            "evil.example/x'k3j9x2m8q0aa/AB12CD34",
            "chaton.example'K3J9X2M8Q0AA/AB12CD34",
            "chaton.example'k3j9x2m8q0aa/AB12CD34#court",
        ] {
            assert!(Invite::parse(bad).is_err(), "{bad:?} accepted");
        }
        let id = random_id().unwrap();
        assert!(is_id(&id), "{id}");
    }

    #[test]
    fn parses_group_state() {
        let relay = Keys::generate();
        let (alice, bob) = (Keys::generate().public_key(), Keys::generate().public_key());
        let meta = ev(
            &relay,
            Kind::GroupMetadata,
            &[
                &["d", "k3j9x2m8q0aa"],
                &["name", "Les chats"],
                &["private"],
                &["child", "g7w2p5n1c4bb"],
                &["child", "a1b2c3d4e5f6"],
            ],
            1,
        );
        assert_eq!(
            metadata(&meta),
            Metadata {
                name: "Les chats".into(),
                picture: None,
                children: vec!["g7w2p5n1c4bb".into(), "a1b2c3d4e5f6".into()],
                voice: false,
                owner: None,
                ..Default::default()
            }
        );
        let voice = ev(
            &relay,
            Kind::GroupMetadata,
            &[&["d", "v8t3r6m2d5cc"], &["name", "Vocal"], &["livekit"]],
            1,
        );
        assert!(metadata(&voice).voice);
        let laid_out = ev(
            &relay,
            Kind::GroupMetadata,
            &[
                &["d", "k3j9x2m8q0aa"],
                &["child", "g7w2p5n1c4bb", "texte"],
                &["child", "a1b2c3d4e5f6"],
                &["category", "texte", "Salons textuels"],
                &["slowmode", "10"],
                &["user_limit", "5"],
            ],
            1,
        );
        let m = metadata(&laid_out);
        assert_eq!(m.children, ["g7w2p5n1c4bb", "a1b2c3d4e5f6"]);
        assert_eq!(
            m.placement.get("g7w2p5n1c4bb").map(String::as_str),
            Some("texte")
        );
        assert!(!m.placement.contains_key("a1b2c3d4e5f6"));
        assert_eq!(m.categories[0].name, "Salons textuels");
        assert_eq!((m.slowmode, m.user_limit), (10, 5));
        let present = ev(
            &relay,
            Kind::GroupLivekitParticipants,
            &[
                &["d", "v8t3r6m2d5cc"],
                &["participant", &bob.to_hex()],
                &["participant", &alice.to_hex()],
                &["participant", &bob.to_hex()],
                &["participant", "nope"],
            ],
            1,
        );
        let mut both = vec![alice, bob];
        both.sort();
        assert_eq!(tag_keys(&present, "participant"), both);
        let roles = ev(
            &relay,
            Kind::GroupAdmins,
            &[
                &["d", "k3j9x2m8q0aa"],
                &["p", &alice.to_hex(), "admin"],
                &["p", &bob.to_hex(), "moderator"],
            ],
            1,
        );
        let roles = admins(&roles);
        assert_eq!(roles[&alice], ["admin"]);
        assert_eq!(roles[&bob], ["moderator"]);
        let list = ev(
            &relay,
            Kind::SimpleGroups,
            &[
                &["group", "k3j9x2m8q0aa", "wss://a.example"],
                &["group", "../etc"],
                &["group", "BAD", "wss://x"],
            ],
            1,
        );
        let listed = groups(list.tags.iter().map(|t| t.as_slice()));
        let ids: Vec<_> = listed
            .iter()
            .map(|l| (l.id.as_str(), l.relay.as_str()))
            .collect();
        assert_eq!(ids, [("k3j9x2m8q0aa", "wss://a.example")]);
    }

    #[test]
    fn deleted_messages_are_hidden() {
        let (alice, bob) = (Keys::generate(), Keys::generate());
        let h: &[&str] = &["h", "g7w2p5n1c4bb"];
        let first = ev(&alice, Kind::ChatMessage, &[h], 20);
        let second = ev(&bob, Kind::ChatMessage, &[h], 10);
        let gone = ev(&bob, Kind::ChatMessage, &[h], 15);
        let deletion = ev(
            &alice,
            Kind::GroupDeleteEvent,
            &[h, &["e", &gone.id.to_hex()]],
            30,
        );
        let shown = visible(
            [&first, &second, &gone].into_iter(),
            [&deletion].into_iter(),
        );
        let ids: Vec<EventId> = shown.iter().map(|m| m.id).collect();
        assert_eq!(ids, [second.id, first.id]);
        assert_eq!(shown[0].channel, "g7w2p5n1c4bb");
    }
}
