//! Search in my messages. On this device only: the server can't read them.

use std::collections::BTreeSet;

use nostr::prelude::*;
use serde::Serialize;

use crate::Result;
use crate::community::tag_values;
use crate::session::Session;

/// At most this many hits, the newest.
pub const MAX_HITS: usize = 50;

/// A message whose text holds the query.
#[derive(Debug, Clone, Serialize)]
pub struct Hit {
    pub id: EventId,
    pub author: PublicKey,
    pub text: String,
    pub created_at: Timestamp,
    /// A DM: its conversation (every member, sorted).
    pub room: Option<Vec<PublicKey>>,
    /// A channel message: its community and channel.
    pub community: Option<String>,
    pub channel: Option<String>,
}

impl Session {
    /// My DMs and channel messages that contain `query` (case ignored), as
    /// shown: deleted ones out, edits applied. Newest first.
    // ponytail: scans every message on each search. An FTS index (encrypted
    // like the rest of the database) if it gets slow.
    pub async fn search_messages(&self, query: &str) -> Result<Vec<Hit>> {
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let found = |text: &str| text.to_lowercase().contains(&query);
        let mut hits: Vec<Hit> = self
            .messages_all()
            .await?
            .into_iter()
            .filter(|m| found(&m.text))
            .map(|m| Hit {
                id: m.id,
                author: m.sender,
                text: m.text,
                created_at: m.created_at,
                room: Some(m.room),
                community: None,
                channel: None,
            })
            .collect();
        let stored = self
            .client
            .database()
            .query(Filter::new().kind(Kind::ChatMessage))
            .await?;
        let channels: BTreeSet<&str> = stored
            .iter()
            .filter_map(|ev| tag_values(ev, "h").next())
            .collect();
        for channel in channels {
            // Only the channels of my communities.
            let Some((community, ..)) = self.home(channel).await else {
                continue;
            };
            for m in self.channel_messages(channel).await? {
                if found(&m.text) {
                    hits.push(Hit {
                        id: m.id,
                        author: m.author,
                        text: m.text,
                        created_at: m.created_at,
                        room: None,
                        community: Some(community.clone()),
                        channel: Some(m.channel),
                    });
                }
            }
        }
        hits.sort_by_key(|h| std::cmp::Reverse((h.created_at, h.id)));
        hits.truncate(MAX_HITS);
        Ok(hits)
    }
}
