//! Reporting a channel message to the moderation: a NIP-56 `1984` rumor,
//! gift-wrapped to each moderator (spec § 9, Modération).

use std::collections::HashSet;

use nostr::nips::nip59::{GiftWrapBuilder, UnwrappedGift};
use nostr_sdk::prelude::*;
use serde::Serialize;

use crate::session::Session;
use crate::{Error, Result, event};

pub const REASONS: [&str; 7] = [
    "nudity",
    "malware",
    "profanity",
    "illegal",
    "spam",
    "impersonation",
    "other",
];
pub const MAX_NOTE: usize = 512;

/// A report I received, its message checked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Report {
    pub id: EventId,
    pub reporter: PublicKey,
    pub reason: String,
    pub note: String,
    pub created_at: u64,
    /// The message, as its author signed it.
    pub message: EventId,
    pub channel: String,
    pub author: PublicKey,
    pub text: String,
    pub sent_at: u64,
}

impl Session {
    /// Reports `message` (a channel message of `community` I have) to its moderators.
    pub async fn report(
        &self,
        community: &str,
        message: EventId,
        reason: &str,
        note: &str,
    ) -> Result<()> {
        if !REASONS.contains(&reason) || note.len() > MAX_NOTE {
            return Err(Error::Invalid("reason or note".into()));
        }
        let ev = self
            .client
            .database()
            .event_by_id(&message)
            .await?
            .filter(|ev| ev.kind == Kind::ChatMessage)
            .ok_or(Error::NotFound)?;
        let me = self.account().pubkey;
        let tags = [
            Tag::parse(["h", community])?,
            Tag::parse(["e", &message.to_hex(), reason])?,
            Tag::public_key(ev.pubkey),
            Tag::parse(["event", &ev.as_json()])?,
        ];
        let rumor = event::builder(Kind::Reporting, tags, note)?.finalize_unsigned(me);
        let mut sent = false;
        for pk in self.moderators(community).await? {
            if pk == me {
                continue;
            }
            let gift = GiftWrapBuilder::new(pk, rumor.clone()).finalize(&self.keys)?;
            sent |= self.send_to_inbox(pk, &gift).await.is_ok();
        }
        if sent {
            Ok(())
        } else {
            Err(Error::NotDelivered("no moderator reached".into()))
        }
    }

    /// The reports on `community` I received and didn't file away, newest
    /// first; none if I can't act on them.
    // ponytail: opens every gift wrap I have on each call, like rooms do; index them if it gets slow.
    pub async fn reports(&self, community: &str) -> Result<Vec<Report>> {
        let Some(c) = self
            .communities()
            .await?
            .into_iter()
            .find(|c| c.id == community)
        else {
            return Ok(Vec::new());
        };
        if !c.perms.iter().any(|p| p == "manage_messages") {
            return Ok(Vec::new());
        }
        let channels: HashSet<&str> = c.channels.iter().map(|ch| ch.id.as_str()).collect();
        let members: HashSet<PublicKey> = self
            .members(community)
            .await?
            .into_iter()
            .map(|m| m.pubkey)
            .collect();
        let me = self.account().pubkey;
        let wraps = self
            .client
            .database()
            .query(Filter::new().kind(Kind::GiftWrap).pubkey(me))
            .await?;
        let mut out: Vec<Report> = wraps
            .iter()
            .filter_map(|w| UnwrappedGift::from_gift_wrap(&self.keys, w).ok())
            .filter(|g| g.rumor.pubkey == g.sender && members.contains(&g.sender))
            .filter_map(|g| read(g.rumor, community, &channels))
            .filter(|r| !self.report_dismissed(&r.id))
            .collect();
        out.sort_by_key(|r| (std::cmp::Reverse(r.created_at), r.id));
        out.dedup_by_key(|r| r.id);
        Ok(out)
    }
}

/// A `1984` rumor about a message of `community`, checked (spec § 9, Modération).
fn read(mut rumor: UnsignedEvent, community: &str, channels: &HashSet<&str>) -> Option<Report> {
    if rumor.kind != Kind::Reporting || rumor.content.len() > MAX_NOTE {
        return None;
    }
    let tag = |name: &str| {
        rumor
            .tags
            .iter()
            .map(Tag::as_slice)
            .find(|t| t.first().map(String::as_str) == Some(name))
            .map(<[String]>::to_vec)
    };
    let h = tag("h")?;
    let e = tag("e")?;
    let p = tag("p")?;
    let message = Event::from_json(tag("event")?.get(1)?).ok()?;
    let (id, reason) = (e.get(1)?, e.get(2)?);
    let channel = message.tags.iter().find_map(|t| match t.as_slice() {
        [k, v, ..] if k == "h" => Some(v.clone()),
        _ => None,
    })?;
    let ok = h.get(1).map(String::as_str) == Some(community)
        && REASONS.contains(&reason.as_str())
        && message.verify().is_ok()
        && message.kind == Kind::ChatMessage
        && message.id.to_hex() == *id
        && p.get(1) == Some(&message.pubkey.to_hex())
        && channels.contains(channel.as_str());
    ok.then(|| Report {
        id: rumor.id(),
        reporter: rumor.pubkey,
        reason: reason.clone(),
        note: rumor.content.clone(),
        created_at: rumor.created_at.as_secs(),
        message: message.id,
        channel,
        author: message.pubkey,
        text: message.content.clone(),
        sent_at: message.created_at.as_secs(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_holds_only_with_its_signed_message() {
        let author = Keys::generate();
        let reporter = Keys::generate();
        let msg = EventBuilder::new(Kind::ChatMessage, "spam spam")
            .tag(Tag::parse(["h", "chan"]).unwrap())
            .finalize(&author)
            .unwrap();
        let rumor = |message: &Event, community: &str| {
            EventBuilder::new(Kind::Reporting, "note")
                .tags([
                    Tag::parse(["h", community]).unwrap(),
                    Tag::parse(["e", &msg.id.to_hex(), "spam"]).unwrap(),
                    Tag::public_key(author.public_key()),
                    Tag::parse(["event", &message.as_json()]).unwrap(),
                ])
                .finalize_unsigned(reporter.public_key())
        };
        let channels = HashSet::from(["chan"]);
        let r = read(rumor(&msg, "comm"), "comm", &channels).expect("valid");
        assert_eq!(
            (r.author, r.text.as_str()),
            (author.public_key(), "spam spam")
        );
        assert!(read(rumor(&msg, "other"), "comm", &channels).is_none());
        // The reporter can't put words in the author's mouth.
        let mut forged = msg.clone();
        forged.content = "something else".into();
        assert!(read(rumor(&forged, "comm"), "comm", &channels).is_none());
    }
}
