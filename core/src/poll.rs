//! Polls in channels (spec § 9, Sondage and Vote): a `9` with NIP-88's
//! `option` tags, answered by `1018` votes, the latest of each key counting.

use std::collections::HashMap;

use nostr::prelude::*;
use serde::Serialize;

/// A vote (NIP-88 response).
pub const VOTE: Kind = Kind::Custom(1018);
pub const MIN_OPTIONS: usize = 2;
pub const MAX_OPTIONS: usize = 10;
pub const MAX_LABEL: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PollOption {
    pub id: String,
    pub label: String,
    /// Who chose it, by their latest vote.
    pub voters: Vec<PublicKey>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Poll {
    pub options: Vec<PollOption>,
    pub multiple: bool,
    pub ends_at: Option<Timestamp>,
    /// My choices, empty if I haven't voted.
    pub mine: Vec<String>,
    /// How many keys voted.
    pub voters: u32,
}

impl Poll {
    /// The poll `ev` carries, if its tags hold up; none otherwise (the message stays).
    pub fn of(ev: &Event) -> Option<Self> {
        let mut options: Vec<PollOption> = Vec::new();
        let (mut multiple, mut ends_at) = (false, None);
        for tag in ev.tags.iter() {
            match tag.as_slice() {
                [k, id, label, ..] if k == "option" => {
                    let id_ok = (1..=8).contains(&id.len())
                        && id
                            .bytes()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
                    let label_ok = (1..=MAX_LABEL).contains(&label.len());
                    if !id_ok || !label_ok || options.iter().any(|o| &o.id == id) {
                        return None;
                    }
                    options.push(PollOption {
                        id: id.clone(),
                        label: label.clone(),
                        voters: Vec::new(),
                    });
                }
                [k, v, ..] if k == "polltype" => match v.as_str() {
                    "singlechoice" => multiple = false,
                    "multiplechoice" => multiple = true,
                    _ => return None,
                },
                [k, v, ..] if k == "endsAt" => {
                    ends_at = Some(Timestamp::from(v.parse::<u64>().ok()?))
                }
                _ => {}
            }
        }
        (MIN_OPTIONS..=MAX_OPTIONS)
            .contains(&options.len())
            .then_some(Poll {
                options,
                multiple,
                ends_at,
                mine: Vec::new(),
                voters: 0,
            })
    }

    /// What `vote` chooses, if it's a valid vote here: empty takes a vote back.
    pub fn choice(&self, vote: &Event) -> Option<Vec<String>> {
        let mut chosen: Vec<String> = Vec::new();
        for r in vote.tags.iter().filter_map(|t| match t.as_slice() {
            [k, id, ..] if k == "response" => Some(id),
            _ => None,
        }) {
            if !self.options.iter().any(|o| &o.id == r) || chosen.contains(r) {
                return None;
            }
            chosen.push(r.clone());
        }
        let late = self.ends_at.is_some_and(|end| vote.created_at > end);
        (!late && (self.multiple || chosen.len() <= 1)).then_some(chosen)
    }

    /// Counts `votes` (already for this poll): each key's latest valid vote.
    pub fn tally<'a>(&mut self, votes: impl Iterator<Item = &'a Event>, me: PublicKey) {
        let mut latest: HashMap<PublicKey, (Timestamp, EventId, Vec<String>)> = HashMap::new();
        for v in votes {
            let Some(chosen) = self.choice(v) else {
                continue;
            };
            let newer = latest
                .get(&v.pubkey)
                .is_none_or(|(at, id, _)| (v.created_at, v.id) > (*at, *id));
            if newer {
                latest.insert(v.pubkey, (v.created_at, v.id, chosen));
            }
        }
        let mut keys: Vec<_> = latest
            .into_iter()
            .filter(|(_, (_, _, c))| !c.is_empty())
            .collect();
        keys.sort_by_key(|(_, (at, id, _))| (*at, *id));
        for (pk, (_, _, chosen)) in keys {
            self.voters += 1;
            if pk == me {
                self.mine = chosen.clone();
            }
            for o in &mut self.options {
                if chosen.contains(&o.id) {
                    o.voters.push(pk);
                }
            }
        }
    }
}

/// The tags of a poll with `options` (spec § 9, Sondage); ids are their place.
pub fn tags(
    options: &[String],
    multiple: bool,
    ends_at: Option<Timestamp>,
) -> Result<Vec<Tag>, crate::Error> {
    let bad = |m: &str| crate::Error::Invalid(m.into());
    if !(MIN_OPTIONS..=MAX_OPTIONS).contains(&options.len()) {
        return Err(bad("a poll has 2 to 10 options"));
    }
    let mut tags = Vec::new();
    for (i, label) in options.iter().enumerate() {
        let label = label.trim();
        if !(1..=MAX_LABEL).contains(&label.len()) {
            return Err(bad("an option is 1 to 100 bytes"));
        }
        tags.push(Tag::parse(["option", &i.to_string(), label]).map_err(|e| bad(&e.to_string()))?);
    }
    let kind = if multiple {
        "multiplechoice"
    } else {
        "singlechoice"
    };
    tags.push(Tag::parse(["polltype", kind]).map_err(|e| bad(&e.to_string()))?);
    if let Some(end) = ends_at {
        tags.push(
            Tag::parse(["endsAt", &end.as_secs().to_string()]).map_err(|e| bad(&e.to_string()))?,
        );
    }
    Ok(tags)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(keys: &Keys, kind: Kind, tags: &[&[&str]], at: u64) -> Event {
        let tags = tags.iter().map(|t| Tag::parse(t.iter().copied()).unwrap());
        EventBuilder::new(kind, "")
            .tags(tags)
            .custom_created_at(Timestamp::from_secs(at))
            .finalize(keys)
            .unwrap()
    }

    #[test]
    fn the_latest_valid_vote_of_each_key_counts() {
        let (alice, bob) = (Keys::generate(), Keys::generate());
        let opts = [["option", "a", "Croquettes"], ["option", "b", "Pâtée"]];
        let mut tags: Vec<&[&str]> = opts.iter().map(|t| t.as_slice()).collect();
        tags.push(&["endsAt", "100"]);
        let mut poll = Poll::of(&ev(&alice, Kind::ChatMessage, &tags, 1)).unwrap();
        assert!(!poll.multiple);
        let votes = [
            ev(&bob, VOTE, &[&["response", "a"]], 2),
            ev(&bob, VOTE, &[&["response", "b"]], 3),
            // Two choices on a single-choice poll, unknown option, too late: ignored.
            ev(&bob, VOTE, &[&["response", "a"], &["response", "b"]], 4),
            ev(&alice, VOTE, &[&["response", "z"]], 4),
            ev(&alice, VOTE, &[&["response", "a"]], 101),
            ev(&alice, VOTE, &[&["response", "a"]], 5),
            ev(&alice, VOTE, &[], 6),
        ];
        poll.tally(votes.iter(), alice.public_key());
        assert_eq!(poll.voters, 1, "alice took hers back");
        assert!(poll.mine.is_empty());
        assert_eq!(poll.options[1].voters, vec![bob.public_key()]);
        assert!(
            Poll::of(&ev(
                &alice,
                Kind::ChatMessage,
                &[&["option", "a", "seule"]],
                1
            ))
            .is_none()
        );
    }
}
