//! Scheduled events in channels (spec § 9, Événement): a `9` with NIP-52's
//! `title`, `start`, `end` and `location`, answered by `31925` RSVPs.

use std::collections::HashMap;

use nostr::prelude::*;
use serde::Serialize;

/// An answer to an event (NIP-52 RSVP).
pub const RSVP: Kind = Kind::Custom(31925);
pub const STATUSES: [&str; 3] = ["accepted", "tentative", "declined"];
const MAX_TITLE: usize = 100;
const MAX_LOCATION: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Schedule {
    pub title: String,
    pub start: Timestamp,
    pub end: Option<Timestamp>,
    pub location: Option<String>,
    /// Who comes, who may: by their latest answer.
    pub going: Vec<PublicKey>,
    pub maybe: Vec<PublicKey>,
    /// My answer, if any.
    pub mine: Option<String>,
}

fn value<'a>(ev: &'a Event, name: &str) -> Option<&'a String> {
    ev.tags.iter().find_map(|t| match t.as_slice() {
        [k, v, ..] if k == name => Some(v),
        _ => None,
    })
}

impl Schedule {
    /// The event `ev` announces, if its tags hold up; none otherwise (the message stays).
    pub fn of(ev: &Event) -> Option<Self> {
        let title = value(ev, "title")?;
        let start = Timestamp::from(value(ev, "start")?.parse::<u64>().ok()?);
        let end = match value(ev, "end") {
            Some(v) => Some(Timestamp::from(v.parse::<u64>().ok()?)).filter(|e| *e > start),
            None => None,
        };
        let location = value(ev, "location").cloned();
        let ok = (1..=MAX_TITLE).contains(&title.len())
            && (value(ev, "end").is_none() || end.is_some())
            && location
                .as_ref()
                .is_none_or(|l| (1..=MAX_LOCATION).contains(&l.len()));
        ok.then(|| Schedule {
            title: title.clone(),
            start,
            end,
            location,
            going: Vec::new(),
            maybe: Vec::new(),
            mine: None,
        })
    }

    /// Whether `rsvp` answers the event `id` by the rules (spec § 9).
    pub fn answers(rsvp: &Event, id: &EventId) -> bool {
        let hex = id.to_hex();
        value(rsvp, "d") == Some(&hex)
            && value(rsvp, "e") == Some(&hex)
            && value(rsvp, "status").is_some_and(|s| STATUSES.contains(&s.as_str()))
    }

    /// Counts `rsvps` (already for this event): each key's latest answer.
    pub fn tally<'a>(
        &mut self,
        id: &EventId,
        rsvps: impl Iterator<Item = &'a Event>,
        me: PublicKey,
    ) {
        let mut latest: HashMap<PublicKey, &Event> = HashMap::new();
        for r in rsvps.filter(|r| Self::answers(r, id)) {
            let newer = latest
                .get(&r.pubkey)
                .is_none_or(|l| (r.created_at, r.id) > (l.created_at, l.id));
            if newer {
                latest.insert(r.pubkey, r);
            }
        }
        let mut all: Vec<&Event> = latest.into_values().collect();
        all.sort_by_key(|r| (r.created_at, r.id));
        for r in all {
            let status = value(r, "status").map(String::as_str);
            match status {
                Some("accepted") => self.going.push(r.pubkey),
                Some("tentative") => self.maybe.push(r.pubkey),
                _ => {}
            }
            if r.pubkey == me {
                self.mine = status.map(str::to_string);
            }
        }
    }

    /// Not over yet at `now`: before its end, or within an hour of its start.
    pub fn upcoming(&self, now: Timestamp) -> bool {
        let over = self.end.unwrap_or(self.start + 3600);
        over > now
    }
}

/// The tags of an event (spec § 9, Événement), checked like a reader would.
pub fn tags(
    title: &str,
    start: Timestamp,
    end: Option<Timestamp>,
    location: Option<&str>,
) -> Result<Vec<Tag>, crate::Error> {
    let bad = |m: &str| crate::Error::Invalid(m.into());
    let (title, location) = (
        title.trim(),
        location.map(str::trim).filter(|l| !l.is_empty()),
    );
    if !(1..=MAX_TITLE).contains(&title.len()) {
        return Err(bad("an event's title is 1 to 100 bytes"));
    }
    if end.is_some_and(|e| e <= start) {
        return Err(bad("an event ends after it starts"));
    }
    if location.is_some_and(|l| l.len() > MAX_LOCATION) {
        return Err(bad("a location is 256 bytes at most"));
    }
    let tag = |v: [&str; 2]| Tag::parse(v).map_err(|e| bad(&e.to_string()));
    let mut tags = vec![
        tag(["title", title])?,
        tag(["start", &start.as_secs().to_string()])?,
    ];
    if let Some(end) = end {
        tags.push(tag(["end", &end.as_secs().to_string()])?);
    }
    if let Some(l) = location {
        tags.push(tag(["location", l])?);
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
    fn each_key_answers_once_its_latest_counting() {
        let (alice, bob) = (Keys::generate(), Keys::generate());
        let party = ev(
            &alice,
            Kind::ChatMessage,
            &[&["title", "Jeux"], &["start", "100"]],
            1,
        );
        let mut s = Schedule::of(&party).unwrap();
        let id = party.id.to_hex();
        let answer = |k: &Keys, status: &str, at| {
            ev(
                k,
                RSVP,
                &[&["d", &id], &["e", &id], &["status", status]],
                at,
            )
        };
        let rsvps = [
            answer(&bob, "accepted", 2),
            answer(&bob, "tentative", 3),
            answer(&alice, "accepted", 2),
            answer(&alice, "dancing", 4),
        ];
        s.tally(&party.id, rsvps.iter(), alice.public_key());
        assert_eq!(
            (s.going.clone(), s.maybe.clone()),
            (vec![alice.public_key()], vec![bob.public_key()])
        );
        assert_eq!(s.mine.as_deref(), Some("accepted"));
        assert!(s.upcoming(Timestamp::from_secs(3000)) && !s.upcoming(Timestamp::from_secs(3700)));
        let backwards = &[&["title", "x"][..], &["start", "100"], &["end", "50"]];
        assert!(Schedule::of(&ev(&alice, Kind::ChatMessage, backwards, 1)).is_none());
    }
}
