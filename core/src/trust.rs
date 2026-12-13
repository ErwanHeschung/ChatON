//! Who is who (spec protocol § 14): a safety number to compare in person, the
//! keys I checked that way, and the first key I saw behind each handle, to warn
//! when an instance starts answering with another one. Kept on this device
//! only, in `trust.json`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use nostr_sdk::prelude::PublicKey;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha512};

use crate::Result;
use crate::session::{Peer, Session};

pub(crate) const FILE: &str = "trust.json";

#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Trust {
    /// Handle → the key I take for it: the first one seen, or one I accepted.
    #[serde(default)]
    handles: BTreeMap<String, PublicKey>,
    /// Keys whose safety number I compared.
    #[serde(default)]
    verified: BTreeSet<PublicKey>,
}

impl Trust {
    pub(crate) fn load(dir: &Path) -> Self {
        std::fs::read(dir.join(FILE))
            .ok()
            .and_then(|raw| serde_json::from_slice(&raw).ok())
            .unwrap_or_default()
    }

    /// Sets `verified` and `key_changed` on `peer`; a handle seen for the
    /// first time is taken as is (trust on first use). Whether to save.
    fn vouch(&mut self, peer: &mut Peer) -> bool {
        peer.verified = self.verified.contains(&peer.pubkey);
        let Some(handle) = &peer.handle else {
            return false;
        };
        match self.handles.get(handle) {
            Some(known) => {
                peer.key_changed = *known != peer.pubkey;
                false
            }
            None => {
                self.handles.insert(handle.clone(), peer.pubkey);
                true
            }
        }
    }
}

/// 60 digits in 12 groups of 5, the same on both sides: SHA-512 of both keys,
/// sorted, each group from 5 bytes modulo 100 000.
pub fn safety_number(a: &PublicKey, b: &PublicKey) -> String {
    let (lo, hi) = if a.to_bytes() <= b.to_bytes() {
        (a, b)
    } else {
        (b, a)
    };
    let digest = Sha512::new()
        .chain_update(b"chaton-safety-number-v0")
        .chain_update(lo.to_bytes())
        .chain_update(hi.to_bytes())
        .finalize();
    digest
        .chunks(5)
        .take(12)
        .map(|c| {
            let n = c.iter().fold(0u64, |n, b| n << 8 | u64::from(*b));
            format!("{:05}", n % 100_000)
        })
        .collect::<Vec<_>>()
        .join(" ")
}

impl Session {
    /// `peer` with what I know of its key.
    pub(crate) fn vouched(&self, mut peer: Peer) -> Peer {
        let mut trust = self.trust.lock().unwrap_or_else(|e| e.into_inner());
        if trust.vouch(&mut peer) {
            drop(self.save_trust(&trust));
        }
        peer
    }

    /// The number to compare with `pubkey`'s, in person or on a call.
    pub fn safety_number(&self, pubkey: &PublicKey) -> String {
        safety_number(&self.account().pubkey, pubkey)
    }

    /// I compared our safety numbers (or take it back). Verifying a key also
    /// makes it the one for its handle.
    pub async fn set_verified(&self, pubkey: PublicKey, verified: bool) -> Result<()> {
        if verified {
            self.accept_key(pubkey).await?;
        }
        let mut trust = self.trust.lock().unwrap_or_else(|e| e.into_inner());
        match verified {
            true => trust.verified.insert(pubkey),
            false => trust.verified.remove(&pubkey),
        };
        self.save_trust(&trust)
    }

    /// Takes `pubkey` as the key of its handle from now on (after a warning).
    pub async fn accept_key(&self, pubkey: PublicKey) -> Result<()> {
        let Some(handle) = self.peer(pubkey).await.handle else {
            return Ok(());
        };
        let mut trust = self.trust.lock().unwrap_or_else(|e| e.into_inner());
        trust.handles.insert(handle, pubkey);
        self.save_trust(&trust)
    }

    fn save_trust(&self, trust: &Trust) -> Result<()> {
        std::fs::write(self.dir().join(FILE), serde_json::to_vec(trust)?)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nostr_sdk::prelude::Keys;

    fn peer(handle: &str, pubkey: PublicKey) -> Peer {
        Peer {
            handle: Some(handle.into()),
            pubkey,
            npub: String::new(),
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

    #[test]
    fn first_key_seen_stays_until_another_is_accepted() {
        let (a, b) = (Keys::generate().public_key(), Keys::generate().public_key());
        let number = safety_number(&a, &b);
        assert_eq!(number, safety_number(&b, &a));
        assert_eq!(number.len(), 12 * 5 + 11);
        assert_ne!(number, safety_number(&a, &a));
        // The example of spec § 14, computed apart (Python hashlib).
        let g = |hex| PublicKey::from_hex(hex).unwrap();
        assert_eq!(
            safety_number(
                &g("79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798"),
                &g("c6047f9441ed7d6d3045406e95c07cd85c778e4b8cef3ca7abac09b95c709ee5"),
            ),
            "24971 68857 03136 67493 11577 83333 91120 35182 16500 86589 45776 85931"
        );

        let mut trust = Trust::default();
        let mut first = peer("erwan@a.fr", a);
        assert!(trust.vouch(&mut first));
        assert!(!first.key_changed && !first.verified);
        let mut other = peer("erwan@a.fr", b);
        assert!(!trust.vouch(&mut other));
        assert!(other.key_changed);
        // Another instance's erwan is someone else, not a change.
        let mut elsewhere = peer("erwan@b.fr", b);
        trust.vouch(&mut elsewhere);
        assert!(!elsewhere.key_changed);
        trust.handles.insert("erwan@a.fr".into(), b);
        trust.verified.insert(b);
        let mut accepted = peer("erwan@a.fr", b);
        trust.vouch(&mut accepted);
        assert!(!accepted.key_changed && accepted.verified);
    }
}
