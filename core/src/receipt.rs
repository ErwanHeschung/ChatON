//! Read receipts in DMs (spec § 5, Accusés de lecture): opt-in and
//! reciprocal, one stored gift wrap per other member.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use nostr::nips::nip59::{GiftWrapBuilder, UnwrappedGift};
use nostr_sdk::prelude::*;
use serde::Serialize;

use crate::Result;
use crate::community::Update;
use crate::session::Session;
use crate::typing::MAX_TYPING_ROOM;
use crate::{dm, event};

pub const READ: Kind = Kind::Custom(9017);

/// My last receipt's time: the next one is at least a second later, so the
/// latest never ties with the one before.
// ponytail: per process, not per session or room; a restart within the
// same second can tie, and the older then may win until the next read.
static LAST: AtomicU64 = AtomicU64::new(0);

/// `reader` has read message `id` of a conversation, and what came before.
#[derive(Debug, Clone, Serialize)]
pub struct Receipt {
    pub reader: PublicKey,
    pub id: EventId,
    pub at: Timestamp,
}

/// The conversation and the receipt in `rumor`, if it is one for me.
fn receipt(
    me: PublicKey,
    sender: PublicKey,
    rumor: &UnsignedEvent,
) -> Option<(Vec<PublicKey>, Receipt)> {
    if rumor.kind != READ || sender == me {
        return None;
    }
    let members: Vec<PublicKey> = rumor.tags.public_keys().collect();
    let room = dm::room(sender, &members);
    if !room.contains(&me) || room.len() > MAX_TYPING_ROOM {
        return None;
    }
    let id = rumor.tags.event_ids().next()?;
    let at = rumor.created_at;
    Some((
        room,
        Receipt {
            reader: sender,
            id,
            at,
        },
    ))
}

impl Session {
    /// I've read up to message `id` of the conversation with `to`: tells
    /// the other members, if my receipts are on. Best effort.
    pub async fn read_dm(&self, to: &[PublicKey], id: EventId) -> Result<()> {
        let me = self.keys.public_key();
        let room = dm::room(me, to);
        if !self.receipts() || room.len() > MAX_TYPING_ROOM {
            return Ok(());
        }
        let others: Vec<PublicKey> = room.into_iter().filter(|pk| *pk != me).collect();
        let tags = others
            .iter()
            .map(|pk| Tag::public_key(*pk))
            .chain([Tag::event(id)]);
        let now = Timestamp::now().as_secs();
        let at = LAST.fetch_max(now, Ordering::SeqCst).max(now - 1) + 1;
        LAST.fetch_max(at, Ordering::SeqCst);
        let rumor = event::builder(READ, tags, "")?
            .custom_created_at(Timestamp::from(at))
            .finalize_unsigned(me);
        for pk in others {
            let gift = GiftWrapBuilder::new(pk, rumor.clone()).finalize(&self.keys)?;
            drop(self.send_to_inbox(pk, &gift).await);
        }
        Ok(())
    }

    /// The latest receipt of each other member of the conversation with
    /// `to`; none while my receipts are off.
    // ponytail: opens every gift wrap, like messages_all.
    pub async fn receipts_in(&self, to: &[PublicKey]) -> Result<Vec<Receipt>> {
        let me = self.keys.public_key();
        if !self.receipts() {
            return Ok(Vec::new());
        }
        let room = dm::room(me, to);
        let filter = Filter::new().kind(Kind::GiftWrap).pubkey(me);
        let mut latest: HashMap<PublicKey, Receipt> = HashMap::new();
        for ev in self.client.database().query(filter).await? {
            let Ok(UnwrappedGift { sender, rumor }) =
                UnwrappedGift::from_gift_wrap(&self.keys, &ev)
            else {
                continue;
            };
            if let Some((r, receipt)) = receipt(me, sender, &rumor)
                && r == room
                && latest.get(&sender).is_none_or(|old| old.at < receipt.at)
            {
                latest.insert(sender, receipt);
            }
        }
        Ok(latest.into_values().collect())
    }

    /// A receipt that just came, if my receipts are on.
    pub(crate) fn read_update(&self, ev: &Event) -> Option<Update> {
        if !self.receipts() {
            return None;
        }
        let UnwrappedGift { sender, rumor } = UnwrappedGift::from_gift_wrap(&self.keys, ev).ok()?;
        let (room, receipt) = receipt(self.keys.public_key(), sender, &rumor)?;
        Some(Update::Read { room, receipt })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_receipt_names_its_conversation_and_message() {
        let (alice, bob) = (Keys::generate(), Keys::generate());
        let id = EventId::from_slice(&[7; 32]).unwrap();
        let rumor = event::builder(
            READ,
            [Tag::public_key(bob.public_key()), Tag::event(id)],
            "",
        )
        .unwrap()
        .finalize_unsigned(alice.public_key());
        let (room, r) = receipt(bob.public_key(), alice.public_key(), &rumor).unwrap();
        assert_eq!(room, dm::room(alice.public_key(), &[bob.public_key()]));
        assert_eq!((r.reader, r.id), (alice.public_key(), id));
        // Mine, or not addressed to me: nothing.
        assert!(receipt(alice.public_key(), alice.public_key(), &rumor).is_none());
        assert!(receipt(Keys::generate().public_key(), alice.public_key(), &rumor).is_none());
    }
}
