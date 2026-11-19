//! A community's metadata key (spec protocol § 13, Clé de métadonnées): 32
//! bytes its creator draws, passed in the invite link after `#` and kept in my
//! 10009's private part. It hides names, topics, pictures, reasons and
//! presence statuses from the relay, as a NIP-44 v2 conversation key.
//!
//! Settings are sealed the same way each time (the nonce comes from the key
//! and the value): the relay compares a 9002 with the last one to judge what
//! changed. Statuses and reasons, which it doesn't compare, get a fresh nonce,
//! or the four statuses would read as four fixed texts.

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use nostr::nips::nip44::v2::{self, ConversationKey};
use sha2::{Digest, Sha256};

use crate::{Error, Result};

pub type Key = [u8; 32];

pub(crate) fn new_key() -> Result<Key> {
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).map_err(|e| Error::Invalid(e.to_string()))?;
    Ok(key)
}

/// As it goes after the `#` of an invite, and in my 10009.
pub(crate) fn encode(key: &Key) -> String {
    URL_SAFE_NO_PAD.encode(key)
}

pub(crate) fn decode(text: &str) -> Option<Key> {
    URL_SAFE_NO_PAD.decode(text).ok()?.try_into().ok()
}

/// A setting sealed with `key`, the same text each time; empty stays empty.
pub(crate) fn seal(key: &Key, value: &str) -> Result<String> {
    let nonce: [u8; 32] = Sha256::new()
        .chain_update(b"chaton-meta-nonce")
        .chain_update(key)
        .chain_update(value.as_bytes())
        .finalize()
        .into();
    sealed(key, value, nonce)
}

/// A status or reason sealed with `key` if there's one, a new text each time.
pub(crate) fn seal_fresh(key: Option<&Key>, value: &str) -> Result<String> {
    let Some(key) = key else {
        return Ok(value.to_string());
    };
    sealed(key, value, new_key()?)
}

fn sealed(key: &Key, value: &str, nonce: [u8; 32]) -> Result<String> {
    if value.is_empty() {
        return Ok(String::new());
    }
    let sealed =
        v2::encrypt_to_bytes_with_nonce(&ConversationKey::new(*key), value.as_bytes(), nonce)
            .map_err(|e| Error::Invalid(e.to_string()))?;
    Ok(STANDARD.encode(sealed))
}

/// `value` sealed with `key` if there's one (a community from before has none).
pub(crate) fn seal_with(key: Option<&Key>, value: &str) -> Result<String> {
    match key {
        Some(key) => seal(key, value),
        None => Ok(value.to_string()),
    }
}

pub(crate) fn open(key: &Key, value: &str) -> Option<String> {
    let bytes = STANDARD.decode(value).ok()?;
    let plain = v2::decrypt_to_bytes(&ConversationKey::new(*key), &bytes).ok()?;
    String::from_utf8(plain).ok()
}

/// `value` opened by whichever of `keys` sealed it; as is otherwise: in the
/// clear (a community from before), or sealed with a key I don't have.
pub(crate) fn reveal(keys: &[Key], value: &str) -> String {
    keys.iter()
        .find_map(|k| open(k, value))
        .unwrap_or_else(|| value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sealed_the_same_each_time_and_only_for_its_key() {
        let (key, other) = (new_key().unwrap(), new_key().unwrap());
        let name = seal(&key, "Les chats").unwrap();
        assert_eq!(seal(&key, "Les chats").unwrap(), name);
        assert_ne!(seal(&key, "Les chiens").unwrap(), name);
        assert_ne!(seal(&other, "Les chats").unwrap(), name);
        assert_eq!(reveal(&[other, key], &name), "Les chats");
        assert_eq!(reveal(&[other], &name), name);
        assert_eq!(reveal(&[key], "en clair"), "en clair");
        assert_eq!(seal(&key, "").unwrap(), "");
        let away = seal_fresh(Some(&key), "idle").unwrap();
        assert_ne!(seal_fresh(Some(&key), "idle").unwrap(), away);
        assert_eq!(reveal(&[key], &away), "idle");
        assert_eq!(seal_fresh(None, "idle").unwrap(), "idle");
        assert_eq!(decode(&encode(&key)), Some(key));
        // A 100-byte name fits the relay's 260 characters (spec § 13).
        assert_eq!(seal(&key, &"x".repeat(100)).unwrap().len(), 260);
    }
}
