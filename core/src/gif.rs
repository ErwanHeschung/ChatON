//! GIF search through my instance, when it has a provider (spec/federation.md
//! § 3, GIF). The chosen GIF is then sent as an ordinary encrypted attachment
//! (protocol § 10): no one who receives it contacts the provider.

use reqwest::{Method, StatusCode};
use serde::{Deserialize, Serialize};

use crate::session::{Session, http};
use crate::{Error, Result, media};

const PATH: &str = "/api/gif";
const MAX_IMAGE: usize = 8 << 20;

/// One GIF: tokens to fetch its small and full images with [`Session::gif_image`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gif {
    pub preview: String,
    pub full: String,
    pub width: u32,
    pub height: u32,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GifPage {
    pub results: Vec<Gif>,
    /// Give it back as `pos` for the next page; empty: no more.
    pub next: String,
}

#[derive(Deserialize)]
struct Provider {
    provider: String,
}

impl Session {
    /// The provider to credit in the picker, `None` when my instance has none.
    pub async fn gif_provider(&self) -> Result<Option<String>> {
        let resp = http().get(self.gif_url("")).send().await?;
        match resp.status() {
            StatusCode::OK => Ok(Some(resp.json::<Provider>().await?.provider)),
            StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED => Ok(None),
            status => Err(Error::Server(status.to_string())),
        }
    }

    /// GIFs for `query` (trending when empty), from `pos` on.
    pub async fn gif_search(&self, query: &str, pos: &str) -> Result<GifPage> {
        let body = serde_json::json!({ "q": query, "pos": pos }).to_string();
        let resp = self
            .nip98(Method::POST, &self.gif_url("/search"), body)
            .await?;
        match resp.status() {
            StatusCode::OK => Ok(resp.json().await?),
            status => Err(Error::Server(status.to_string())),
        }
    }

    /// An image of a search result, by its token.
    pub async fn gif_image(&self, token: &str) -> Result<Vec<u8>> {
        if token.len() != 32 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error::Invalid("gif token".into()));
        }
        let resp = http()
            .get(self.gif_url(&format!("/{token}")))
            .send()
            .await?;
        if resp.status() != StatusCode::OK {
            return Err(Error::Server(resp.status().to_string()));
        }
        if resp.content_length().is_some_and(|n| n > MAX_IMAGE as u64) {
            return Err(Error::TooLarge);
        }
        let bytes = resp.bytes().await?;
        if bytes.len() > MAX_IMAGE {
            return Err(Error::TooLarge);
        }
        Ok(bytes.to_vec())
    }

    fn gif_url(&self, path: &str) -> String {
        format!("{}{PATH}{path}", media::http_base(&self.account().relay))
    }
}
