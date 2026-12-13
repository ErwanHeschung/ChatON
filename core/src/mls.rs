//! Encrypted communities (spec protocol § 13): one MLS group per audience (a
//! community, each private channel), kept in line with who the relay says
//! should be in it. Each device is a member of its own, with an MLS signing key
//! that never leaves it; its identity is my Nostr key, bound by the signed
//! envelope (9012) each change travels in.
//!
//! The openmls state lives in memory and is saved, encrypted, to `mls.bin`
//! after each change (openmls' SQLite storage links another libsqlite3 than
//! nostr-sqlite).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use nostr_sdk::prelude::{
    Event, Filter, Keys, Kind, PublicKey, ReqTarget, SingleLetterTag, Tag, Timestamp,
};
use openmls::prelude::tls_codec::{Deserialize as _, Serialize as _};
use openmls::prelude::*;
use openmls_basic_credential::SignatureKeyPair;
use openmls_memory_storage::MemoryStorage;
use openmls_rust_crypto::RustCrypto;
use sha2::{Digest, Sha256};

use crate::community::tag_values;
use crate::session::{Session, TIMEOUT};
use crate::{Error, Result};

pub(crate) const MESSAGE: Kind = Kind::Custom(9011);
pub(crate) const COMMIT: Kind = Kind::Custom(9012);
pub(crate) const GROUP_INFO: Kind = Kind::Custom(9013);
/// A device's key package, to be added to DM rooms (spec § 15).
pub(crate) const KEY_PACKAGE: Kind = Kind::Custom(30443);
pub(crate) const FILE: &str = "mls.bin";
const SUITE: Ciphersuite = Ciphersuite::MLS_128_DHKEMX25519_AES128GCM_SHA256_Ed25519;
/// Messages are padded to a multiple of this (spec § 13, Groupes).
const PADDING: usize = 256;
/// Past epochs whose keys stay, for messages sent just before a change.
const PAST_EPOCHS: usize = 5;
/// Rounds of a group's sync: each lost race costs one.
pub(crate) const ROUNDS: usize = 8;
/// Label of a voice channel's key (spec § 13, Vocal).
#[cfg(feature = "voice")]
const VOICE_LABEL: &str = "chaton-voice";
/// Slots of LiveKit's key ring the epochs take turns in.
#[cfg(feature = "voice")]
pub(crate) const VOICE_SLOTS: u64 = 16;

/// Who should be in one MLS group (spec § 13, Groupes), from the relay's state.
pub(crate) struct Audience {
    /// The community, or a private channel.
    pub group: String,
    pub members: HashSet<PublicKey>,
    /// Who may create (or recreate) this group: an epoch-0 9013 counts only
    /// by one of them (spec § 13, État du groupe).
    pub starters: HashSet<PublicKey>,
    /// A welcome into it sent to me, and when (DM rooms, spec § 15): of no
    /// use for a group recreated since.
    pub welcome: Option<(Vec<u8>, Timestamp)>,
}

struct Provider {
    crypto: RustCrypto,
    storage: MemoryStorage,
}

impl OpenMlsProvider for Provider {
    type CryptoProvider = RustCrypto;
    type RandProvider = RustCrypto;
    type StorageProvider = MemoryStorage;
    fn storage(&self) -> &MemoryStorage {
        &self.storage
    }
    fn crypto(&self) -> &RustCrypto {
        &self.crypto
    }
    fn rand(&self) -> &RustCrypto {
        &self.crypto
    }
}

#[derive(serde::Serialize, serde::Deserialize, Default)]
struct Header {
    /// This device's MLS signing key (public part; the pair is in the storage).
    signer: Vec<u8>,
    /// Group → its generation: the id of its 9013 at epoch 0.
    generations: HashMap<String, String>,
}

pub(crate) struct Mls {
    provider: Provider,
    signer: SignatureKeyPair,
    credential: CredentialWithKey,
    generations: HashMap<String, String>,
    path: PathBuf,
    key: [u8; 32],
}

fn mls_err(e: impl std::fmt::Display) -> Error {
    Error::Mls(e.to_string())
}

/// The Nostr key an MLS credential names.
fn identity(credential: &Credential) -> Result<PublicKey> {
    let basic = BasicCredential::try_from(credential.clone()).map_err(mls_err)?;
    Ok(PublicKey::from_slice(basic.identity())?)
}

fn group_id(group: &str) -> GroupId {
    GroupId::from_slice(group.as_bytes())
}

/// A 9011 MLS let me read: whose leaf sent it, in which group, and what.
pub(crate) struct Opened {
    pub envelope: Event,
    pub group: String,
    pub sender: PublicKey,
    pub plain: Vec<u8>,
}

/// The MLS application message a 9011 carries.
fn sealed(ev: &Event) -> Option<ProtocolMessage> {
    let bytes = B64.decode(&ev.content).ok()?;
    let msg = MlsMessageIn::tls_deserialize_exact(&bytes)
        .ok()?
        .try_into_protocol_message()
        .ok()?;
    (msg.content_type() == ContentType::Application).then_some(msg)
}

/// The key package a 30443 carries, if valid and of its author (spec § 15).
pub(crate) fn key_package_of(ev: &Event) -> Option<KeyPackage> {
    let bytes = B64.decode(&ev.content).ok()?;
    let kp = KeyPackageIn::tls_deserialize_exact(&bytes)
        .ok()?
        .validate(&RustCrypto::default(), ProtocolVersion::Mls10)
        .ok()?;
    let theirs = identity(kp.leaf_node().credential()).ok()? == ev.pubkey;
    (theirs && kp.ciphersuite() == SUITE).then_some(kp)
}

/// The signature key of a key package's device.
pub(crate) fn device_key(kp: &KeyPackage) -> Vec<u8> {
    kp.leaf_node().signature_key().as_slice().to_vec()
}

/// The Nostr key a key package names.
pub(crate) fn owner_of(kp: &KeyPackage) -> Result<PublicKey> {
    identity(kp.leaf_node().credential())
}

/// A commit's effect, as its 9012 declares it.
pub(crate) struct Effect {
    pub add: HashSet<PublicKey>,
    pub remove: HashSet<PublicKey>,
}

impl Effect {
    fn of(ev: &Event) -> Self {
        let keys = |name| {
            tag_values(ev, name)
                .filter_map(|k| PublicKey::from_hex(k).ok())
                .collect()
        };
        Self {
            add: keys("add"),
            remove: keys("remove"),
        }
    }
}

impl Mls {
    /// Loads this device's state from `dir`, or starts one with a new signing key.
    /// The file is encrypted with a key derived from my secret key.
    pub(crate) fn open(dir: &Path, keys: &Keys) -> Result<Self> {
        let key: [u8; 32] = Sha256::new()
            .chain_update(b"chaton-mls-v0")
            .chain_update(keys.secret_key().as_secret_bytes())
            .finalize()
            .into();
        let path = dir.join(FILE);
        let storage = MemoryStorage::default();
        let header = match std::fs::read(&path) {
            Ok(raw) => load(&key, &raw, &storage)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Header::default(),
            Err(e) => return Err(e.into()),
        };
        let signer = match header.signer.is_empty() {
            true => {
                let signer = SignatureKeyPair::new(SUITE.signature_algorithm()).map_err(mls_err)?;
                signer.store(&storage).map_err(mls_err)?;
                signer
            }
            false => SignatureKeyPair::read(&storage, &header.signer, SUITE.signature_algorithm())
                .ok_or_else(|| Error::Mls("signing key missing".into()))?,
        };
        let credential = CredentialWithKey {
            credential: BasicCredential::new(keys.public_key().to_bytes().to_vec()).into(),
            signature_key: signer.public().into(),
        };
        let mls = Self {
            provider: Provider {
                crypto: RustCrypto::default(),
                storage,
            },
            signer,
            credential,
            generations: header.generations,
            path,
            key,
        };
        mls.save()?;
        Ok(mls)
    }

    fn save(&self) -> Result<()> {
        let header = Header {
            signer: self.signer.public().to_vec(),
            generations: self.generations.clone(),
        };
        let mut plain = Vec::new();
        let json = serde_json::to_vec(&header)?;
        plain.extend((json.len() as u32).to_be_bytes());
        plain.extend(json);
        let values = self.provider.storage.values.read().map_err(mls_err)?;
        for (k, v) in values.iter() {
            for part in [k, v] {
                plain.extend((part.len() as u32).to_be_bytes());
                plain.extend(part);
            }
        }
        let mut nonce = [0u8; 12];
        getrandom::fill(&mut nonce).map_err(mls_err)?;
        let cipher = Aes256Gcm::new(&self.key.into())
            .encrypt(&Nonce::from(nonce), plain.as_slice())
            .map_err(|_| Error::Mls("can't encrypt the state".into()))?;
        let tmp = self.path.with_extension("tmp");
        std::fs::write(&tmp, [nonce.as_slice(), &cipher].concat())?;
        std::fs::rename(tmp, &self.path)?;
        Ok(())
    }

    fn join_config() -> MlsGroupJoinConfig {
        MlsGroupJoinConfig::builder()
            .use_ratchet_tree_extension(true)
            .padding_size(PADDING)
            .max_past_epochs(PAST_EPOCHS)
            .build()
    }

    /// This device's `d` in its 30443: from its MLS signing key.
    pub(crate) fn device(&self) -> String {
        hex::encode(&Sha256::digest(self.signer.public())[..8])
    }

    /// A new last-resort key package of this device (spec § 15). Its private
    /// part stays in the state, for the welcomes still on their way.
    // ponytail: old key packages' private parts are never dropped (a few hundred bytes each).
    pub(crate) fn key_package(&mut self) -> Result<Vec<u8>> {
        // Its leaf says it knows the extension, or it doesn't validate.
        let capabilities = Capabilities::builder()
            .extensions(vec![ExtensionType::LastResort])
            .build();
        let bundle = KeyPackage::builder()
            .leaf_node_capabilities(capabilities)
            .mark_as_last_resort()
            .build(SUITE, &self.provider, &self.signer, self.credential.clone())
            .map_err(mls_err)?;
        self.save()?;
        bundle
            .key_package()
            .tls_serialize_detached()
            .map_err(mls_err)
    }

    /// Adds `devices` to `g`: the commit and the welcome, pending until merged.
    pub(crate) fn add(
        &mut self,
        g: &mut MlsGroup,
        devices: &[KeyPackage],
    ) -> Result<(Vec<u8>, Vec<u8>)> {
        let (commit, welcome, _) = g
            .add_members(&self.provider, &self.signer, devices)
            .map_err(mls_err)?;
        Ok((
            commit.tls_serialize_detached().map_err(mls_err)?,
            welcome.tls_serialize_detached().map_err(mls_err)?,
        ))
    }

    /// Enters `group` of `generation` by a welcome, if one of my key packages
    /// is in it.
    pub(crate) fn welcome(&mut self, group: &str, generation: &str, welcome: &[u8]) -> Result<()> {
        let msg = MlsMessageIn::tls_deserialize_exact(welcome).map_err(mls_err)?;
        let MlsMessageBodyIn::Welcome(welcome) = msg.extract() else {
            return Err(Error::Mls("not a welcome".into()));
        };
        self.forget(group)?;
        let mut g =
            StagedWelcome::new_from_welcome(&self.provider, &Self::join_config(), welcome, None)
                .map_err(mls_err)?
                .into_group(&self.provider)
                .map_err(mls_err)?;
        if g.group_id() != &group_id(group) {
            g.delete(&self.provider.storage).map_err(mls_err)?;
            return Err(Error::Mls("welcome into another group".into()));
        }
        self.generations.insert(group.into(), generation.into());
        self.save()
    }

    fn create_config() -> MlsGroupCreateConfig {
        MlsGroupCreateConfig::builder()
            .ciphersuite(SUITE)
            .use_ratchet_tree_extension(true)
            .padding_size(PADDING)
            .max_past_epochs(PAST_EPOCHS)
            .build()
    }

    pub(crate) fn load(&self, group: &str) -> Result<Option<MlsGroup>> {
        MlsGroup::load(&self.provider.storage, &group_id(group)).map_err(mls_err)
    }

    /// My group `group`, if I'm in its generation `generation`.
    fn current(&self, group: &str, generation: &str) -> Result<Option<MlsGroup>> {
        if self.generations.get(group).map(String::as_str) != Some(generation) {
            return Ok(None);
        }
        Ok(self.load(group)?.filter(MlsGroup::is_active))
    }

    /// Drops my state of `group`.
    pub(crate) fn forget(&mut self, group: &str) -> Result<()> {
        if let Some(mut g) = self.load(group)? {
            g.delete(&self.provider.storage).map_err(mls_err)?;
        }
        self.generations.remove(group);
        self.save()
    }

    /// A new group, alone in it: its group info at epoch 0.
    fn create(&mut self, group: &str) -> Result<Vec<u8>> {
        self.forget(group)?;
        let g = MlsGroup::new_with_group_id(
            &self.provider,
            &self.signer,
            &Self::create_config(),
            group_id(group),
            self.credential.clone(),
        )
        .map_err(mls_err)?;
        let info = self.info(&g)?;
        self.save()?;
        Ok(info)
    }

    fn info(&self, g: &MlsGroup) -> Result<Vec<u8>> {
        g.export_group_info(self.provider.crypto(), &self.signer, true)
            .map_err(mls_err)?
            .tls_serialize_detached()
            .map_err(mls_err)
    }

    /// Enters `group` by external commit on `info`: the commit, already
    /// applied here (`forget` it if the relay refuses it).
    fn join(&mut self, group: &str, generation: &str, info: &[u8]) -> Result<Vec<u8>> {
        let msg = MlsMessageIn::tls_deserialize_exact(info).map_err(mls_err)?;
        let MlsMessageBodyIn::GroupInfo(info) = msg.extract() else {
            return Err(Error::Mls("not a group info".into()));
        };
        if info.group_id() != &group_id(group) {
            return Err(Error::Mls("group info of another group".into()));
        }
        self.forget(group)?;
        let (_, bundle) = MlsGroup::external_commit_builder()
            .with_config(Self::join_config())
            .build_group(&self.provider, info, self.credential.clone())
            .map_err(mls_err)?
            .load_psks(&self.provider.storage)
            .map_err(mls_err)?
            .build(
                self.provider.rand(),
                self.provider.crypto(),
                &self.signer,
                |_| true,
            )
            .map_err(mls_err)?
            .finalize(&self.provider)
            .map_err(mls_err)?;
        self.generations.insert(group.into(), generation.into());
        self.save()?;
        let (commit, _, _) = bundle.into_contents();
        commit.tls_serialize_detached().map_err(mls_err)
    }

    /// Applies a 9012 of my current epoch, if it does what it declares (spec § 13).
    fn apply(
        &mut self,
        g: &mut MlsGroup,
        commit: &[u8],
        author: PublicKey,
        said: &Effect,
    ) -> Result<()> {
        let msg = MlsMessageIn::tls_deserialize_exact(commit).map_err(mls_err)?;
        let protocol = msg.try_into_protocol_message().map_err(mls_err)?;
        let processed = g
            .process_message(&self.provider, protocol)
            .map_err(mls_err)?;
        let sender = identity(processed.credential())?;
        let external = matches!(processed.sender(), Sender::NewMemberCommit);
        let ProcessedMessageContent::StagedCommitMessage(staged) = processed.into_content() else {
            return Err(Error::Mls("not a commit".into()));
        };
        let mut added = staged
            .add_proposals()
            .map(|p| identity(p.add_proposal().key_package().leaf_node().credential()))
            .collect::<Result<HashSet<_>>>()?;
        if external {
            added.insert(sender);
        }
        let removed = staged
            .remove_proposals()
            .filter_map(|p| g.member(p.remove_proposal().removed()).cloned())
            .map(|c| identity(&c))
            .collect::<Result<HashSet<_>>>()?;
        let only = |t| {
            [
                ProposalType::Add,
                ProposalType::Remove,
                ProposalType::Update,
                ProposalType::ExternalInit,
            ]
            .contains(&t)
        };
        let removed_others: HashSet<_> = removed.iter().filter(|k| **k != author).collect();
        let said_others: HashSet<_> = said.remove.iter().filter(|k| **k != author).collect();
        if sender != author
            || added != said.add
            || removed_others != said_others
            || !staged
                .queued_proposals()
                .all(|q| only(q.proposal().proposal_type()))
        {
            return Err(Error::Mls("a commit that doesn't do what it says".into()));
        }
        g.merge_staged_commit(&self.provider, *staged)
            .map_err(mls_err)?;
        self.save()
    }

    /// A commit removing the leaves of `who` from `g`, pending until `confirm`.
    fn remove(&mut self, g: &mut MlsGroup, who: &HashSet<PublicKey>) -> Result<Option<Vec<u8>>> {
        let leaves: Vec<LeafNodeIndex> = g
            .members()
            .filter(|m| identity(&m.credential).is_ok_and(|k| who.contains(&k)))
            .map(|m| m.index)
            .collect();
        if leaves.is_empty() {
            return Ok(None);
        }
        let (commit, _, _) = g
            .remove_members(&self.provider, &self.signer, &leaves)
            .map_err(mls_err)?;
        Ok(Some(commit.tls_serialize_detached().map_err(mls_err)?))
    }

    /// `plain` encrypted in my group `group`; `NotFound` if I'm not in it.
    pub(crate) fn seal(&mut self, group: &str, plain: &[u8]) -> Result<Vec<u8>> {
        let mut g = self
            .load(group)?
            .filter(MlsGroup::is_active)
            .ok_or(Error::NotFound)?;
        let msg = g
            .create_message(&self.provider, &self.signer, plain)
            .map_err(mls_err)?;
        self.save()?;
        msg.tls_serialize_detached().map_err(mls_err)
    }

    /// Takes out of `pending` the 9011s of `g` it can read now (its epoch or
    /// an earlier one) and opens them; those it can't (sent before I came in,
    /// or already read) are dropped.
    pub(crate) fn open_due(
        &mut self,
        g: &mut MlsGroup,
        pending: &mut Vec<Event>,
        opened: &mut Vec<Opened>,
    ) -> Result<()> {
        let at = g.epoch();
        let (due, later) = std::mem::take(pending).into_iter().partition(|ev| {
            sealed(ev).is_some_and(|m| m.group_id() == g.group_id() && m.epoch() <= at)
        });
        *pending = later;
        let group = String::from_utf8_lossy(g.group_id().as_slice()).into_owned();
        for envelope in due {
            let Some(msg) = sealed(&envelope) else {
                continue;
            };
            let Ok(processed) = g.process_message(&self.provider, msg) else {
                continue;
            };
            let Ok(sender) = identity(processed.credential()) else {
                continue;
            };
            if let ProcessedMessageContent::ApplicationMessage(app) = processed.into_content() {
                opened.push(Opened {
                    envelope,
                    group: group.clone(),
                    sender,
                    plain: app.into_bytes(),
                });
            }
        }
        self.save()
    }

    /// My epoch of `group`, and `channel`'s voice key at it (spec § 13, Vocal).
    #[cfg(feature = "voice")]
    fn voice_key(&self, group: &str, channel: &str) -> Result<(u64, [u8; 32])> {
        let g = self
            .load(group)?
            .filter(MlsGroup::is_active)
            .ok_or(Error::NotFound)?;
        let key = g
            .export_secret(self.provider.crypto(), VOICE_LABEL, channel.as_bytes(), 32)
            .map_err(mls_err)?;
        let key = key.try_into().map_err(|_| Error::Mls("short key".into()))?;
        Ok((g.epoch().as_u64(), key))
    }

    /// The signature keys of the devices in `g`.
    pub(crate) fn devices(g: &MlsGroup) -> HashSet<Vec<u8>> {
        g.members().map(|m| m.signature_key).collect()
    }

    /// My pending commit in `g` went through: apply it; or not: drop it.
    pub(crate) fn settle(&self, g: &mut MlsGroup, through: bool) -> Result<()> {
        if through {
            g.merge_pending_commit(&self.provider).map_err(mls_err)?;
        } else {
            g.clear_pending_commit(&self.provider.storage)
                .map_err(mls_err)?;
        }
        self.save()
    }

    /// The Nostr keys in `g`.
    pub(crate) fn members(g: &MlsGroup) -> HashSet<PublicKey> {
        g.members()
            .filter_map(|m| identity(&m.credential).ok())
            .collect()
    }
}

/// Reads `mls.bin` into `storage`; returns its header.
fn load(key: &[u8; 32], raw: &[u8], storage: &MemoryStorage) -> Result<Header> {
    let bad = || Error::Mls("unreadable state".into());
    if raw.len() < 12 {
        return Err(bad());
    }
    let nonce: [u8; 12] = raw[..12].try_into().map_err(|_| bad())?;
    let plain = Aes256Gcm::new(key.into())
        .decrypt(&Nonce::from(nonce), &raw[12..])
        .map_err(|_| bad())?;
    let mut parts = Vec::new();
    let mut at = 0;
    while at < plain.len() {
        let n = u32::from_be_bytes(
            plain
                .get(at..at + 4)
                .ok_or_else(bad)?
                .try_into()
                .map_err(|_| bad())?,
        ) as usize;
        parts.push(plain.get(at + 4..at + 4 + n).ok_or_else(bad)?);
        at += 4 + n;
    }
    let (header, values) = parts.split_first().ok_or_else(bad)?;
    let mut map = storage.values.write().map_err(mls_err)?;
    for [k, v] in values.as_chunks::<2>().0 {
        map.insert(k.to_vec(), v.to_vec());
    }
    Ok(serde_json::from_slice(header)?)
}

/// A 9013 by who may publish it (spec § 13, État du groupe). The relay
/// doesn't vouch for one: else it could have me join a group it holds keys in.
fn vouched(ev: &Event, a: &Audience) -> bool {
    ev.kind == GROUP_INFO
        && match epoch(ev) {
            0 => a.starters.contains(&ev.pubkey),
            _ => a.members.contains(&ev.pubkey),
        }
}

pub(crate) fn epoch(ev: &Event) -> u64 {
    tag_values(ev, "epoch")
        .next()
        .and_then(|e| e.parse().ok())
        .unwrap_or(u64::MAX)
}

impl Session {
    /// Brings my MLS groups of `community` in line with who should be in them
    /// (spec § 13, Suivre les membres).
    pub(crate) async fn sync_mls(&self, community: &str, relay: &str) -> Result<()> {
        self.sync_mls_with(community, relay, Vec::new())
            .await
            .map(drop)
    }

    /// `sync_mls`, opening the 9011s of `pending` on the way, each before the
    /// commit that ends its epoch (spec § 13, Messages: Ordre).
    pub(crate) async fn sync_mls_with(
        &self,
        community: &str,
        relay: &str,
        mut pending: Vec<Event>,
    ) -> Result<Vec<Opened>> {
        let _one_at_a_time = self.mls_sync.lock().await;
        let mut opened = Vec::new();
        for audience in self.audiences(community, relay).await? {
            if !audience.members.contains(&self.account().pubkey) {
                self.mls()?.forget(&audience.group)?;
                continue;
            }
            for _ in 0..ROUNDS {
                if self
                    .sync_group(relay, &audience, &mut pending, &mut opened)
                    .await?
                {
                    break;
                }
            }
        }
        // A new epoch: a new voice key, for the channel I'm in.
        #[cfg(feature = "voice")]
        self.rekey_voice(community, relay).await;
        Ok(opened)
    }

    /// My epoch of `channel`'s group and its voice key now, or `NotFound`.
    #[cfg(feature = "voice")]
    pub(crate) async fn voice_key_now(
        &self,
        community: &str,
        relay: &str,
        channel: &str,
    ) -> Result<(u64, [u8; 32])> {
        let group = self.group_of(community, relay, channel).await?;
        self.mls()?.voice_key(&group, channel)
    }

    /// `channel`'s voice key, entering its group first if I'm not in it yet.
    #[cfg(feature = "voice")]
    pub(crate) async fn voice_key(
        &self,
        community: &str,
        channel: &str,
    ) -> Result<(u64, [u8; 32])> {
        let relay = self.relay_of(community).await?;
        match self.voice_key_now(community, &relay, channel).await {
            Err(Error::NotFound) => {}
            done => return done,
        }
        self.sync_mls(community, &relay).await?;
        self.voice_key_now(community, &relay, channel).await
    }

    /// Opens a 9011 of my live subscription: with my group as it is, or once
    /// caught up if it comes from a later epoch.
    pub(crate) async fn open_message(&self, community: &str, ev: &Event) -> Result<Vec<Opened>> {
        let mut pending = vec![ev.clone()];
        let mut opened = Vec::new();
        {
            let _one_at_a_time = self.mls_sync.lock().await;
            let group = sealed(ev).ok_or_else(|| Error::Mls("not a message".into()))?;
            let mut mls = self.mls()?;
            let mine = MlsGroup::load(&mls.provider.storage, group.group_id()).map_err(mls_err)?;
            if let Some(mut g) = mine.filter(MlsGroup::is_active) {
                mls.open_due(&mut g, &mut pending, &mut opened)?;
            }
        }
        if pending.is_empty() {
            return Ok(opened);
        }
        let relay = self.relay_of(community).await?;
        self.sync_mls_with(community, &relay, pending).await
    }

    /// `plain` encrypted in `group` of `community`, entering it first if I'm not in it yet.
    pub(crate) async fn seal(&self, community: &str, group: &str, plain: &[u8]) -> Result<Vec<u8>> {
        {
            let _one_at_a_time = self.mls_sync.lock().await;
            match self.mls()?.seal(group, plain) {
                Err(Error::NotFound) => {}
                done => return done,
            }
        }
        let relay = self.relay_of(community).await?;
        self.sync_mls(community, &relay).await?;
        let _one_at_a_time = self.mls_sync.lock().await;
        match self.mls()?.seal(group, plain) {
            Err(Error::NotFound) => Err(Error::NotDelivered(
                "restricted: not in this channel's group".into(),
            )),
            done => done,
        }
    }

    /// The Nostr key of each device my device has in `group`'s MLS group, sorted.
    pub fn encrypted_members(&self, group: &str) -> Result<Vec<PublicKey>> {
        let mls = self.mls()?;
        let Some(g) = mls.load(group)?.filter(MlsGroup::is_active) else {
            return Ok(Vec::new());
        };
        let mut all: Vec<PublicKey> = g
            .members()
            .filter_map(|m| identity(&m.credential).ok())
            .collect();
        all.sort();
        Ok(all)
    }

    pub(crate) fn mls(&self) -> Result<std::sync::MutexGuard<'_, Mls>> {
        self.mls.lock().map_err(mls_err)
    }

    /// One round on one group: `true` once it's in line, `false` to go again
    /// (something changed, or the relay took another commit first).
    pub(crate) async fn sync_group(
        &self,
        relay: &str,
        a: &Audience,
        pending: &mut Vec<Event>,
        opened: &mut Vec<Opened>,
    ) -> Result<bool> {
        let g = a.group.as_str();
        let filter = Filter::new()
            .kinds([COMMIT, GROUP_INFO])
            .custom_tag(SingleLetterTag::LOWERCASE_H, g);
        let events = self
            .client
            .fetch_events(ReqTarget::single(relay, [filter]))
            .timeout(TIMEOUT)
            .await?;
        let mut infos: Vec<&Event> = events.iter().filter(|e| vouched(e, a)).collect();
        infos.sort_by_key(|e| epoch(e));
        let manage = a.starters.contains(&self.account().pubkey);
        let mut commits: Vec<&Event> = events.iter().filter(|e| e.kind == COMMIT).collect();
        commits.sort_by_key(|e| epoch(e));

        // 1. No group yet: create it, if I may.
        let first = infos.first().filter(|e| epoch(e) == 0);
        let (Some(first), Some(last)) = (first, infos.last()) else {
            if manage {
                self.new_group(relay, g).await?;
            }
            return Ok(true);
        };
        let generation = first.id.to_hex();
        let mine = self.mls()?.current(g, &generation)?;
        let Some(mut group) = mine else {
            // 3. Not in it: by the welcome I got (spec § 15), if it's for this device.
            if let Some((welcome, at)) = &a.welcome
                && *at >= first.created_at
                && self.mls()?.welcome(g, &generation, welcome).is_ok()
            {
                return Ok(false);
            }
            // Else enter on my own.
            let commit =
                self.mls()?
                    .join(g, &generation, &B64.decode(&last.content).map_err(mls_err)?);
            let commit = match commit {
                Ok(commit) => commit,
                Err(_) if manage => {
                    self.new_group(relay, g).await?;
                    return Ok(true);
                }
                Err(e) => return Err(e),
            };
            let me = self.account().pubkey.to_hex();
            let tags = [
                Tag::parse(["epoch", &epoch(last).to_string()])?,
                Tag::parse(["add", &me])?,
            ];
            if let Err(e) = self
                .group_event(relay, COMMIT, g, tags, &B64.encode(commit))
                .await
            {
                self.mls()?.forget(g)?;
                return lost_race(e);
            }
            self.publish_info(relay, g).await?;
            return Ok(false);
        };

        // 2. Catch up.
        let start = group.epoch().as_u64();
        for ev in commits.iter().filter(|e| epoch(e) >= start) {
            if epoch(ev) != group.epoch().as_u64() {
                break; // a hole: the next round sees more
            }
            self.mls()?.open_due(&mut group, pending, opened)?;
            let applied = B64.decode(&ev.content).map_err(mls_err).and_then(|commit| {
                self.mls()?
                    .apply(&mut group, &commit, ev.pubkey, &Effect::of(ev))
            });
            if applied.is_err() {
                // Blocked: no honest client goes past it (spec § 13, Changements).
                if manage {
                    self.new_group(relay, g).await?;
                }
                return Ok(true);
            }
            if !group.is_active() {
                self.mls()?.forget(g)?; // removed
                return Ok(false);
            }
        }

        self.mls()?.open_due(&mut group, pending, opened)?;

        // 4. Remove who has to go.
        let extra: HashSet<PublicKey> = Mls::members(&group)
            .into_iter()
            .filter(|k| !a.members.contains(k))
            .collect();
        if !extra.is_empty() {
            let at = group.epoch().as_u64();
            let commit = self.mls()?.remove(&mut group, &extra)?;
            if let Some(commit) = commit {
                let mut tags = vec![Tag::parse(["epoch", &at.to_string()])?];
                for k in &extra {
                    tags.push(Tag::parse(["remove", &k.to_hex()])?);
                }
                match self
                    .group_event(relay, COMMIT, g, tags, &B64.encode(commit))
                    .await
                {
                    Ok(_) => {
                        let mls = self.mls()?;
                        group.merge_pending_commit(&mls.provider).map_err(mls_err)?;
                        mls.save()?;
                    }
                    Err(e) => {
                        let mls = self.mls()?;
                        group
                            .clear_pending_commit(&mls.provider.storage)
                            .map_err(mls_err)?;
                        mls.save()?;
                        drop(mls);
                        return lost_race(e);
                    }
                }
            }
        }

        // 5. Publish the state if the relay's is behind.
        if epoch(last) < group.epoch().as_u64() {
            self.publish_info(relay, g).await?;
        }
        Ok(true)
    }

    /// Creates (or recreates) `group` and publishes its 9013 at epoch 0.
    async fn new_group(&self, relay: &str, g: &str) -> Result<()> {
        let info = self.mls()?.create(g)?;
        let tags = [Tag::parse(["epoch", "0"])?];
        let ev = self
            .group_event(relay, GROUP_INFO, g, tags, &B64.encode(info))
            .await?;
        let mut mls = self.mls()?;
        mls.generations.insert(g.into(), ev.id.to_hex());
        mls.save()
    }

    /// My group info of `g`, at my epoch. A relay already past it refuses it: fine.
    pub(crate) async fn publish_info(&self, relay: &str, g: &str) -> Result<()> {
        let (info, at) = {
            let mls = self.mls()?;
            let group = mls.load(g)?.ok_or(Error::NotFound)?;
            (mls.info(&group)?, group.epoch().as_u64())
        };
        let tags = [Tag::parse(["epoch", &at.to_string()])?];
        drop(
            self.group_event(relay, GROUP_INFO, g, tags, &B64.encode(info))
                .await,
        );
        Ok(())
    }
}

/// A refused commit: another round if it lost a race, else the error.
pub(crate) fn lost_race(e: Error) -> Result<bool> {
    match e {
        Error::NotDelivered(reason) if reason.contains("epoch") => Ok(false),
        e => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "chaton-mls-{}",
            Keys::generate().public_key().to_hex()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn group_info_only_by_who_may_publish_it() {
        let (boss, member, relay) = (Keys::generate(), Keys::generate(), Keys::generate());
        let a = Audience {
            group: "g".into(),
            members: HashSet::from([boss.public_key(), member.public_key()]),
            starters: HashSet::from([boss.public_key()]),
            welcome: None,
        };
        let info = |keys: &Keys, n: &str| {
            let tags = [
                Tag::parse(["h", "g"]).unwrap(),
                Tag::parse(["epoch", n]).unwrap(),
            ];
            crate::event::build(keys, GROUP_INFO, tags, "").unwrap()
        };
        assert!(vouched(&info(&boss, "0"), &a));
        assert!(!vouched(&info(&member, "0"), &a));
        assert!(!vouched(&info(&relay, "0"), &a));
        assert!(vouched(&info(&member, "3"), &a));
        assert!(!vouched(&info(&relay, "3"), &a));
    }

    #[test]
    fn join_check_reload_remove() {
        let (alice, bob) = (Keys::generate(), Keys::generate());
        let (a_dir, b_dir) = (dir(), dir());
        let mut a = Mls::open(&a_dir, &alice).unwrap();
        let mut b = Mls::open(&b_dir, &bob).unwrap();
        let info = a.create("c").unwrap();
        a.generations.insert("c".into(), "gen".into());
        let join = b.join("c", "gen", &info).unwrap();

        // Applied only if it does what its 9012 says, and comes from its author.
        let mut g = a.current("c", "gen").unwrap().unwrap();
        let says = |add: &[&Keys], remove: &[&Keys]| Effect {
            add: add.iter().map(|k| k.public_key()).collect(),
            remove: remove.iter().map(|k| k.public_key()).collect(),
        };
        assert!(
            a.apply(&mut g, &join, bob.public_key(), &says(&[], &[]))
                .is_err()
        );
        assert!(
            a.apply(&mut g, &join, alice.public_key(), &says(&[&bob], &[]))
                .is_err()
        );
        a.apply(&mut g, &join, bob.public_key(), &says(&[&bob], &[]))
            .unwrap();
        assert_eq!(
            Mls::members(&g),
            [alice.public_key(), bob.public_key()].into()
        );

        // Saved, encrypted: it comes back, and it's no use with another key.
        drop(a);
        assert!(Mls::open(&a_dir, &bob).is_err());
        let mut a = Mls::open(&a_dir, &alice).unwrap();
        let mut g = a.current("c", "gen").unwrap().unwrap();
        assert_eq!(g.epoch().as_u64(), 1);

        // Bob removed: his device sees it's out.
        let commit = a
            .remove(&mut g, &[bob.public_key()].into())
            .unwrap()
            .unwrap();
        g.merge_pending_commit(&a.provider).unwrap();
        let mut gb = b.current("c", "gen").unwrap().unwrap();
        b.apply(&mut gb, &commit, alice.public_key(), &says(&[], &[&bob]))
            .unwrap();
        assert!(!gb.is_active());
        assert!(b.current("c", "gen").unwrap().is_none());
        for d in [a_dir, b_dir] {
            std::fs::remove_dir_all(d).unwrap();
        }
    }

    #[test]
    fn welcomed_by_key_package() {
        let (alice, bob) = (Keys::generate(), Keys::generate());
        let (a_dir, b_dir) = (dir(), dir());
        let mut a = Mls::open(&a_dir, &alice).unwrap();
        let mut b = Mls::open(&b_dir, &bob).unwrap();
        let kp = b.key_package().unwrap();
        let ev = |by: &Keys| crate::event::build(by, KEY_PACKAGE, [], &B64.encode(&kp)).unwrap();
        // Only its author's.
        assert!(key_package_of(&ev(&alice)).is_none());
        let kp = key_package_of(&ev(&bob)).expect("a valid key package");
        assert_eq!(owner_of(&kp).unwrap(), bob.public_key());

        a.create("r").unwrap();
        let mut g = a.load("r").unwrap().unwrap();
        let (_, welcome) = a.add(&mut g, &[kp]).unwrap();
        a.settle(&mut g, true).unwrap();
        // Not Alice's to open: none of her key packages is in it.
        assert!(
            Mls::open(&dir(), &alice)
                .unwrap()
                .welcome("r", "gen", &welcome)
                .is_err()
        );
        b.welcome("r", "gen", &welcome).unwrap();
        let mut gb = b.current("r", "gen").unwrap().unwrap();
        assert_eq!(gb.epoch(), g.epoch());
        let env = |bytes: &[u8]| {
            let h = Tag::parse(["h", "r"]).unwrap();
            crate::event::build(&alice, MESSAGE, [h], &B64.encode(bytes)).unwrap()
        };
        let mut pending = vec![env(&a.seal("r", b"premier").unwrap())];
        let mut opened = Vec::new();
        b.open_due(&mut gb, &mut pending, &mut opened).unwrap();
        assert_eq!(opened[0].plain, b"premier");
        for d in [a_dir, b_dir] {
            std::fs::remove_dir_all(d).unwrap();
        }
    }

    #[test]
    fn seal_and_open() {
        let (alice, bob) = (Keys::generate(), Keys::generate());
        let (a_dir, b_dir) = (dir(), dir());
        let mut a = Mls::open(&a_dir, &alice).unwrap();
        let mut b = Mls::open(&b_dir, &bob).unwrap();
        let info = a.create("c").unwrap();
        let before = a.seal("c", b"avant").unwrap();
        let join = b.join("c", "gen", &info).unwrap();
        let mut g = a.load("c").unwrap().unwrap();
        let bob_in = Effect {
            add: [bob.public_key()].into(),
            remove: HashSet::new(),
        };
        a.apply(&mut g, &join, bob.public_key(), &bob_in).unwrap();
        let after = a.seal("c", b"apres").unwrap();

        // Bob reads what came after him, once; the rest is dropped.
        let env = |bytes: &[u8]| {
            let h = Tag::parse(["h", "c"]).unwrap();
            crate::event::build(&alice, MESSAGE, [h], &B64.encode(bytes)).unwrap()
        };
        let mut pending = vec![env(&before), env(&after), env(&after)];
        let mut opened = Vec::new();
        let mut gb = b.load("c").unwrap().unwrap();
        b.open_due(&mut gb, &mut pending, &mut opened).unwrap();
        assert!(pending.is_empty());
        let got: Vec<_> = opened
            .iter()
            .map(|o| (o.sender, o.group.as_str(), o.plain.as_slice()))
            .collect();
        assert_eq!(got, [(alice.public_key(), "c", b"apres".as_slice())]);

        // From an epoch Bob hasn't reached: kept for later.
        let mut ga = a.load("c").unwrap().unwrap();
        a.remove(&mut ga, &[bob.public_key()].into()).unwrap();
        ga.merge_pending_commit(&a.provider).unwrap();
        a.save().unwrap();
        let mut pending = vec![env(&a.seal("c", b"plus tard").unwrap())];
        b.open_due(&mut gb, &mut pending, &mut opened).unwrap();
        assert_eq!(pending.len(), 1);
        for d in [a_dir, b_dir] {
            std::fs::remove_dir_all(d).unwrap();
        }
    }
}
