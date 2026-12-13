//! "Someone is typing" (spec § 9 and § 5): ephemeral, never stored.

use nostr::nips::nip44::{self, Version};
use nostr::nips::nip59::GiftWrapSealBuilder;
use nostr::prelude::*;

use crate::Result;
use crate::community::{Update, tag_values};
use crate::session::Session;
use crate::{dm, event};

pub const TYPING: Kind = Kind::Custom(24137);
/// A gift wrap the relay never stores (NIP-59).
pub const EPHEMERAL_WRAP: Kind = Kind::Custom(21059);
/// Past this many members, a conversation shows no typing: one wrap each.
pub const MAX_TYPING_ROOM: usize = 10;

impl Session {
    /// I'm typing in `channel` of `community`.
    pub async fn typing_in_channel(&self, community: &str, channel: &str) -> Result<()> {
        let relay = self.relay_of(community).await?;
        let ev = event::builder(TYPING, [Tag::parse(["h", channel])?], "")?.finalize(&self.keys)?;
        self.client.send_event(&ev).to([relay.as_str()]).await?;
        Ok(())
    }

    /// I'm typing in the conversation with `to`: one ephemeral wrap for
    /// each other member, none for my devices. Best effort.
    pub async fn typing_in_dm(&self, to: &[PublicKey]) -> Result<()> {
        let me = self.keys.public_key();
        let room = dm::room(me, to);
        if room.len() > MAX_TYPING_ROOM {
            return Ok(());
        }
        let others: Vec<PublicKey> = room.into_iter().filter(|pk| *pk != me).collect();
        let tags = others.iter().map(|pk| Tag::public_key(*pk));
        let rumor = event::builder(TYPING, tags, "")?.finalize_unsigned(me);
        for pk in others {
            drop(
                self.send_to_inbox(pk, &wrap(&self.keys, pk, rumor.clone())?)
                    .await,
            );
        }
        Ok(())
    }

    /// Who types where, from a channel's 24137 or a 21059 for me. None if
    /// it's neither, mine, or from someone I hide.
    pub(crate) async fn typing_update(&self, ev: &Event) -> Option<Update> {
        let me = self.keys.public_key();
        let (who, channel, room) = if ev.kind == TYPING {
            (
                ev.pubkey,
                Some(tag_values(ev, "h").next()?.to_string()),
                None,
            )
        } else if ev.kind == EPHEMERAL_WRAP {
            let (sender, rumor) = unwrap(&self.keys, ev)?;
            let members: Vec<PublicKey> = rumor.tags.public_keys().collect();
            let room = dm::room(sender, &members);
            if rumor.kind != TYPING || !room.contains(&me) || room.len() > MAX_TYPING_ROOM {
                return None;
            }
            (sender, None, Some(room))
        } else {
            return None;
        };
        if who == me || self.hidden(who, &self.blocks().await.ok()?).await {
            return None;
        }
        Some(Update::Typing { who, channel, room })
    }
}

/// `rumor` sealed by `keys` for `to`, in an ephemeral wrap by a throwaway key.
fn wrap(keys: &Keys, to: PublicKey, rumor: UnsignedEvent) -> Result<Event> {
    let seal = GiftWrapSealBuilder::new(rumor, to).finalize(keys)?;
    let throwaway = Keys::generate();
    let content = nip44::encrypt(throwaway.secret_key(), &to, seal.as_json(), Version::V2)?;
    Ok(EventBuilder::new(EPHEMERAL_WRAP, content)
        .tag(Tag::public_key(to))
        .finalize(&throwaway)?)
}

/// The seal's author and the rumor, if the wrap opens and the seal is theirs.
fn unwrap(keys: &Keys, wrap: &Event) -> Option<(PublicKey, UnsignedEvent)> {
    wrap.verify().ok()?;
    let seal = nip44::decrypt(keys.secret_key(), &wrap.pubkey, &wrap.content).ok()?;
    let seal = Event::from_json(seal).ok()?;
    if seal.kind != Kind::Seal || seal.verify().is_err() {
        return None;
    }
    let rumor = nip44::decrypt(keys.secret_key(), &seal.pubkey, &seal.content).ok()?;
    let rumor = UnsignedEvent::from_json(rumor).ok()?;
    (rumor.pubkey == seal.pubkey && rumor.verify_id().is_ok()).then_some((seal.pubkey, rumor))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typing_wrap_opens_for_its_recipient_only() {
        let (alice, bob, eve) = (Keys::generate(), Keys::generate(), Keys::generate());
        let rumor = event::builder(TYPING, [Tag::public_key(bob.public_key())], "")
            .unwrap()
            .finalize_unsigned(alice.public_key());
        let w = wrap(&alice, bob.public_key(), rumor).unwrap();
        assert_eq!(w.kind, EPHEMERAL_WRAP);
        let (sender, opened) = unwrap(&bob, &w).unwrap();
        assert_eq!((sender, opened.kind), (alice.public_key(), TYPING));
        assert!(unwrap(&eve, &w).is_none());
    }
}
