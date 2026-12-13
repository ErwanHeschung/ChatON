//! Link previews made by the sender (spec § 9, Aperçu de lien): the reader
//! never contacts the site.

use std::time::Duration;

use nostr::prelude::*;
use serde::Serialize;

pub const MAX_TITLE: usize = 200;
pub const MAX_DESCRIPTION: usize = 400;
/// What we read of a page, at most: the head is near the top.
const MAX_PAGE: usize = 512 * 1024;
const TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Preview {
    pub url: String,
    pub title: String,
    pub description: String,
}

impl Preview {
    pub(crate) fn to_tag(&self) -> crate::Result<Tag> {
        Ok(Tag::parse([
            "preview",
            &self.url,
            &self.title,
            &self.description,
        ])?)
    }

    /// The preview a message carries, if it shows a link of its `text`.
    pub(crate) fn from_tags<'a>(
        tags: impl IntoIterator<Item = &'a Tag>,
        text: &str,
    ) -> Option<Self> {
        let preview = tags.into_iter().find_map(|t| match t.as_slice() {
            [k, url, title, description, ..] if k == "preview" => Some(Self {
                url: url.clone(),
                title: clip(title, MAX_TITLE),
                description: clip(description, MAX_DESCRIPTION),
            }),
            _ => None,
        })?;
        preview.shows(text).then_some(preview)
    }

    /// Its link is a web link, there as is in `text`.
    pub(crate) fn shows(&self, text: &str) -> bool {
        web(&self.url) && text.contains(&self.url)
    }
}

fn web(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

fn clip(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// The first http(s) link of `text`, without the punctuation after it.
pub(crate) fn first_link(text: &str) -> Option<&str> {
    text.split_whitespace()
        .find_map(|word| word.find("http").map(|at| &word[at..]))
        .filter(|w| web(w))
        .map(|w| w.trim_end_matches(['.', ',', ':', ';', '"', '\'', '!', '?', ')', ']']))
}

/// The preview of the first link of `text`, or None: the message goes
/// without one whatever fails.
pub(crate) async fn fetch(text: &str) -> Option<Preview> {
    let url = first_link(text)?;
    let mut resp = reqwest::Client::builder()
        .timeout(TIMEOUT)
        .redirect(reqwest::redirect::Policy::limited(3))
        .user_agent("Mozilla/5.0 (compatible; link preview)")
        .build()
        .ok()?
        .get(url)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    let html = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("text/html"));
    if !html {
        return None;
    }
    let mut body = Vec::new();
    while let Ok(Some(chunk)) = resp.chunk().await {
        body.extend_from_slice(&chunk);
        if body.len() >= MAX_PAGE {
            break;
        }
    }
    let (title, description) = read(&String::from_utf8_lossy(&body));
    Some(Preview {
        url: url.to_string(),
        title: clip(&title?, MAX_TITLE),
        description: clip(&description.unwrap_or_default(), MAX_DESCRIPTION),
    })
}

/// Title and description of a page: `og:` first, else `<title>` and `description`.
fn read(html: &str) -> (Option<String>, Option<String>) {
    let lower = html.to_ascii_lowercase(); // same byte offsets
    let (mut title, mut og_title, mut description, mut og_description) = (None, None, None, None);
    let mut at = 0;
    while let Some(start) = lower[at..].find("<meta").map(|i| at + i) {
        let Some(end) = lower[start..].find('>').map(|i| start + i) else {
            break;
        };
        let attrs = attributes(&html[start + 5..end]);
        let get = |name: &str| {
            attrs
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.clone())
        };
        if let Some(content) = get("content") {
            match get("property").or_else(|| get("name")).as_deref() {
                Some("og:title") => og_title = Some(content),
                Some("og:description") => og_description = Some(content),
                Some("description") => description = Some(content),
                _ => {}
            }
        }
        at = end;
    }
    if let Some(open) = lower.find("<title")
        && let Some(start) = lower[open..].find('>').map(|i| open + i + 1)
        && let Some(end) = lower[start..].find("</title").map(|i| start + i)
    {
        title = Some(html[start..end].to_string());
    }
    let tidy = |s: String| {
        let s = decode(&s).split_whitespace().collect::<Vec<_>>().join(" ");
        (!s.is_empty()).then_some(s)
    };
    (
        og_title.or(title).and_then(tidy),
        og_description.or(description).and_then(tidy),
    )
}

/// `name="value"`, `name='value'`, `name=value` and bare names, names lowercased.
fn attributes(tag: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = tag.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
    while !rest.is_empty() {
        let name_end = rest
            .find(|c: char| c.is_whitespace() || c == '=' || c == '/')
            .unwrap_or(rest.len());
        let name = rest[..name_end].to_ascii_lowercase();
        rest = rest[name_end..].trim_start();
        let mut value = String::new();
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            let (v, next) = match after.chars().next() {
                Some(q @ ('"' | '\'')) => {
                    let body = &after[1..];
                    let end = body.find(q).unwrap_or(body.len());
                    (&body[..end], body.get(end + 1..).unwrap_or(""))
                }
                _ => {
                    let end = after.find(char::is_whitespace).unwrap_or(after.len());
                    (&after[..end], &after[end..])
                }
            };
            value = v.to_string();
            rest = next;
        }
        if !name.is_empty() {
            out.push((name, value));
        }
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
    }
    out
}

/// The entities pages actually use in titles.
fn decode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        let Some(semi) = rest.find(';').filter(|i| *i <= 10) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let entity = &rest[1..semi];
        let ch = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" | "#39" => Some('\''),
            "nbsp" => Some(' '),
            _ => entity
                .strip_prefix("#x")
                .or_else(|| entity.strip_prefix("#X"))
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| entity.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &rest[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_og_then_title() {
        let page = r#"<html><head><TITLE> Plain &amp; simple </TITLE>
            <meta name="description" content='A page'>
            <meta content="Le blog &#233;t&#xE9;" property=og:title />
            </head>"#;
        assert_eq!(
            read(page),
            (Some("Le blog été".into()), Some("A page".into()))
        );
        assert_eq!(read("<title>Only</title>"), (Some("Only".into()), None));
        assert_eq!(read("no head"), (None, None));
    }

    #[test]
    fn a_preview_must_show_a_link_of_the_text() {
        assert_eq!(
            first_link("see (https://a.example/x)."),
            Some("https://a.example/x")
        );
        assert_eq!(first_link("ftp://a.example http"), None);
        let tag = Tag::parse(["preview", "https://a.example/x", "T", "D"]).unwrap();
        assert!(Preview::from_tags([&tag], "go https://a.example/x now").is_some());
        assert!(Preview::from_tags([&tag], "go https://evil.example now").is_none());
        let js = Tag::parse(["preview", "javascript:x", "T", "D"]).unwrap();
        assert!(Preview::from_tags([&js], "javascript:x").is_none());
    }
}
