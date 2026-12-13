//! A profile's customization (spec § 3): bio, card colors and image layers. Public,
//! like the rest of the kind 0, and cleaned both when read and when published.

use nostr_sdk::prelude::Metadata;
use serde::{Deserialize, Serialize};

use crate::media;

/// Longest bio, in characters.
pub const MAX_ABOUT: usize = 190;
const MAX_ABOUT_LINES: usize = 6;
pub const MAX_LAYERS: usize = 1;
/// Its key in the kind 0 (other clients ignore it).
const KEY: &str = "chaton";

/// Colors and layers of the profile card.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Style {
    /// Two `#rrggbb` (top, bottom), or none.
    #[serde(default)]
    pub colors: Vec<String>,
    #[serde(default)]
    pub layers: Vec<Layer>,
}

/// An image on the card: center (`x`, `y`) and width (`w`) in card widths,
/// rotation `r` in degrees, opacity `o`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub url: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    #[serde(default)]
    pub r: f64,
    #[serde(default = "opaque")]
    pub o: f64,
}

fn opaque() -> f64 {
    1.0
}

/// Control and bidi characters: text mustn't reorder or hide what's around it.
pub(crate) fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// A bio as shown: line breaks kept, `MAX_ABOUT_LINES` lines and `MAX_ABOUT`
/// characters at most, `None` when empty.
pub(crate) fn about(raw: &str) -> Option<String> {
    let text: String = raw
        .chars()
        .map(|c| if c != '\n' && hidden(c) { ' ' } else { c })
        .collect();
    let about: String = text
        .trim()
        .lines()
        .take(MAX_ABOUT_LINES)
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        .chars()
        .take(MAX_ABOUT)
        .collect();
    let about = about.trim_end();
    (!about.is_empty()).then(|| about.to_owned())
}

fn color(c: &str) -> Option<String> {
    let hex = c.strip_prefix('#')?;
    (hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then(|| c.to_lowercase())
}

fn bounded(v: f64, min: f64, max: f64) -> Option<f64> {
    v.is_finite().then(|| v.clamp(min, max))
}

impl Layer {
    fn clean<S: AsRef<str>>(self, hosts: &[S]) -> Option<Layer> {
        media::allowed(&self.url, hosts)?;
        Some(Layer {
            x: bounded(self.x, 0.0, 1.0)?,
            y: bounded(self.y, 0.0, 2.0)?,
            w: bounded(self.w, 0.05, 1.5)?,
            r: bounded(self.r, -180.0, 180.0)?,
            o: bounded(self.o, 0.1, 1.0)?,
            url: self.url,
        })
    }
}

impl Style {
    /// Two valid colors or none; at most `MAX_LAYERS` layers, hosted on `hosts`,
    /// values brought within bounds.
    pub(crate) fn clean<S: AsRef<str>>(self, hosts: &[S]) -> Style {
        let colors: Vec<String> = self.colors.iter().filter_map(|c| color(c)).collect();
        Style {
            colors: if colors.len() == 2 {
                colors
            } else {
                Vec::new()
            },
            layers: self
                .layers
                .into_iter()
                .filter_map(|l| l.clean(hosts))
                .take(MAX_LAYERS)
                .collect(),
        }
    }

    pub(crate) fn read(profile: &Metadata) -> Style {
        profile
            .custom
            .get(KEY)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default()
    }

    pub(crate) fn write(self, profile: &mut Metadata) {
        if self == Style::default() {
            profile.custom.remove(KEY);
        } else if let Ok(value) = serde_json::to_value(self) {
            profile.custom.insert(KEY.to_owned(), value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "a3f1c2d4e5b6a7980123456789abcdef0123456789abcdef0123456789abcdef";

    fn layer(url: &str) -> Layer {
        Layer {
            url: url.to_owned(),
            x: 2.0,
            y: -1.0,
            w: 0.5,
            r: 0.0,
            o: 0.0,
        }
    }

    #[test]
    fn about_keeps_lines_drops_hidden_characters() {
        assert_eq!(
            about("  hi\u{202e}there\r\n\nsecond  \n").as_deref(),
            Some("hi there\n\nsecond")
        );
        assert_eq!(
            about("1\n2\n3\n4\n5\n6\n7").as_deref(),
            Some("1\n2\n3\n4\n5\n6")
        );
        assert_eq!(
            about(&"é".repeat(300)).map(|a| a.chars().count()),
            Some(MAX_ABOUT)
        );
        assert_eq!(about(" \n\t "), None);
    }

    #[test]
    fn style_clean() {
        let style = Style {
            colors: vec!["#ABCDEF".into(), "#12345".into()],
            layers: vec![
                layer(&format!("https://a.fr/{HASH}.png")),
                layer(&format!("https://evil.example/{HASH}.png")),
                layer("https://a.fr/not-a-hash.png"),
            ],
        }
        .clean(&["a.fr"]);
        assert!(style.colors.is_empty(), "one color alone is dropped");
        assert_eq!(style.layers.len(), 1);
        let l = &style.layers[0];
        assert_eq!((l.x, l.y, l.o), (1.0, 0.0, 0.1));

        let many = Style {
            colors: vec!["#ABCDEF".into(), "#000000".into()],
            layers: vec![layer(&format!("https://a.fr/{HASH}")); 6],
        }
        .clean(&["a.fr"]);
        assert_eq!(many.colors, ["#abcdef", "#000000"]);
        assert_eq!(many.layers.len(), MAX_LAYERS);
    }

    #[test]
    fn style_round_trip_in_profile() {
        let mut profile = Metadata::default();
        let style = Style {
            colors: vec!["#abcdef".into(), "#000000".into()],
            layers: Vec::new(),
        };
        style.clone().write(&mut profile);
        let json = profile.as_json();
        assert!(
            json.contains(r##""chaton":{"colors":["#abcdef","#000000"]"##),
            "{json}"
        );
        let back = Metadata::from_json(&json).unwrap_or_default();
        assert_eq!(Style::read(&back), style);
        Style::default().write(&mut profile);
        assert!(!profile.as_json().contains("chaton"));
    }
}
