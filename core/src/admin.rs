//! Administering my instance from the app, when my key is in its
//! `SERVER_ADMINS` (spec/federation.md § 6, Administrer depuis l'app).

use nostr::prelude::{PublicKey, ToBech32};
use reqwest::{Method, StatusCode};
use serde::{Deserialize, Serialize};

use crate::session::Session;
use crate::{Error, Result, media};

const PATH: &str = "/api/admin";
const RULES_PATH: &str = "/api/admin/rules";

/// What the instance tells its admins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminView {
    pub users: u64,
    pub voice: bool,
    /// `blacklist` or `whitelist`
    pub mode: String,
    pub instances: Vec<String>,
    /// Keys blocked by rules.yaml, as npubs.
    pub keys: Vec<String>,
}

impl Session {
    /// My instance's figures and rules; `None` when I'm not one of its admins
    /// (or it has none).
    pub async fn admin(&self) -> Result<Option<AdminView>> {
        let resp = self
            .nip98(Method::GET, &self.admin_url(PATH), String::new())
            .await?;
        match resp.status() {
            StatusCode::OK => Ok(Some(npubs(resp.json().await?))),
            StatusCode::FORBIDDEN | StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED => {
                Ok(None)
            }
            status => Err(Error::Server(format!(
                "{status}: {}",
                resp.text().await.unwrap_or_default()
            ))),
        }
    }

    /// Replaces my instance's mode, blocked instances and blocked keys; the
    /// instance keeps its limits. Keys: npubs or hex.
    pub async fn set_rules(
        &self,
        mode: &str,
        instances: &[String],
        keys: &[String],
    ) -> Result<AdminView> {
        let keys = keys
            .iter()
            .map(|k| PublicKey::parse(k.trim()).map(|pk| pk.to_hex()))
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| Error::Invalid(format!("key: {e}")))?;
        let body =
            serde_json::json!({ "mode": mode, "instances": instances, "keys": keys }).to_string();
        let resp = self
            .nip98(Method::PUT, &self.admin_url(RULES_PATH), body)
            .await?;
        match resp.status() {
            StatusCode::OK => Ok(npubs(resp.json().await?)),
            StatusCode::FORBIDDEN => Err(Error::NotAllowed),
            StatusCode::BAD_REQUEST => Err(Error::Invalid(resp.text().await.unwrap_or_default())),
            status => Err(Error::Server(format!(
                "{status}: {}",
                resp.text().await.unwrap_or_default()
            ))),
        }
    }

    fn admin_url(&self, path: &str) -> String {
        format!("{}{path}", media::http_base(&self.account().relay))
    }
}

fn npubs(mut view: AdminView) -> AdminView {
    for k in &mut view.keys {
        if let Ok(npub) = PublicKey::parse(k.as_str()).and_then(|pk| Ok(pk.to_bech32()?)) {
            *k = npub;
        }
    }
    view
}
