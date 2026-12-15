package community

import (
	"slices"

	"fiatjaf.com/nostr"
)

// DM rooms in MLS (spec § 15): a small group hosted by its creator's relay,
// which keeps who is in it and orders its commits, without reading anything.
const (
	KindRoom nostr.Kind = 9014
	MaxRoom             = 50
)

type room struct {
	owner   nostr.PubKey
	members []nostr.PubKey
	// The latest 9014: a leave before it doesn't count.
	at nostr.Timestamp
}

func (r *room) has(pk nostr.PubKey) bool { return slices.Contains(r.members, pk) }

// loadRooms: each room's latest 9014, minus who left since.
func (g *Groups) loadRooms() {
	for ev := range g.query(nostr.Filter{Kinds: []nostr.Kind{KindRoom}}, loadLimit) {
		id := groupID(ev)
		if r := g.rooms[id]; r == nil || ev.CreatedAt > r.at {
			g.setRoom(id, ev)
		}
	}
	for ev := range g.query(nostr.Filter{Kinds: []nostr.Kind{nostr.KindSimpleGroupLeaveRequest}}, loadLimit) {
		if r := g.rooms[groupID(ev)]; r != nil && ev.CreatedAt >= r.at {
			r.leave(ev.PubKey)
		}
	}
}

// setRoom applies a 9014; the first one names the owner. g.mu held.
func (g *Groups) setRoom(id string, ev nostr.Event) {
	r := g.rooms[id]
	if r == nil {
		r = &room{owner: ev.PubKey}
		g.rooms[id] = r
	}
	r.members, r.at = roomMembers(ev), ev.CreatedAt
}

func (r *room) leave(pk nostr.PubKey) {
	r.members = slices.DeleteFunc(r.members, func(m nostr.PubKey) bool { return m == pk })
}

func roomMembers(ev nostr.Event) []nostr.PubKey {
	var members []nostr.PubKey
	for t := range ev.Tags.FindAll("p") {
		if pk, err := nostr.PubKeyFromHex(t[1]); err == nil && !slices.Contains(members, pk) {
			members = append(members, pk)
		}
	}
	return members
}

// checkRoom decides on an event for room id, or on a new room; handled false:
// not a room's, the community rules decide. g.mu held.
func (g *Groups) checkRoom(ev nostr.Event) (handled, rejected bool, msg string) {
	id := groupID(ev)
	r := g.rooms[id]
	if r == nil && ev.Kind != KindRoom {
		return false, false, ""
	}
	no := func(format string, args ...any) (bool, bool, string) {
		rejected, msg := reject(format, args...)
		return true, rejected, msg
	}
	switch ev.Kind {
	case KindRoom:
		members := roomMembers(ev)
		switch {
		case !idRe.MatchString(id):
			return no("invalid: room id must be 12 characters a-z 0-9")
		case r == nil && g.groups[id] != nil:
			return no("duplicate: this id is a community's")
		case r == nil && !g.dir.IsLocal(ev.PubKey):
			return no("restricted: a room lives on its creator's instance")
		case r != nil && ev.PubKey != r.owner:
			return no("restricted: only the room's owner changes who is in it")
		case !slices.Contains(members, ev.PubKey):
			return no("invalid: the owner is in the room")
		case len(members) < 2 || len(members) > MaxRoom:
			return no("invalid: a room has 2 to %d members", MaxRoom)
		case len(members) != len(slices.Collect(ev.Tags.FindAll("p"))):
			return no("invalid: bad or repeated p tag")
		case r != nil && ev.CreatedAt <= r.at:
			return no("invalid: older than the room's current list")
		}
	case nostr.KindSimpleGroupLeaveRequest, KindCommit, KindGroupInfo:
		if !r.has(ev.PubKey) {
			return no("restricted: you're not in this room")
		}
	case KindMLSMessage:
		switch k := tagValue(ev, "k"); {
		case !r.has(ev.PubKey):
			return no("restricted: you're not in this room")
		case !slices.Contains([]string{"14", "15", "9018", "7", "5"}, k):
			return no("invalid: a room's message is a 14, a 15, a 9018, a 7 or a 5 (k)")
		}
	default:
		return no("invalid: not something a room has")
	}
	return true, false, ""
}

// savedRoom applies an accepted room event; false: not a room's. g.mu held.
func (g *Groups) savedRoom(ev nostr.Event) bool {
	id := groupID(ev)
	switch r := g.rooms[id]; {
	case ev.Kind == KindRoom:
		before := r != nil
		g.setRoom(id, ev)
		if before {
			f := nostr.Filter{Kinds: []nostr.Kind{KindRoom}, Tags: nostr.TagMap{"h": {id}}}
			for _, old := range slices.Collect(g.query(f, loadLimit)) {
				if old.ID != ev.ID {
					_ = g.store.DeleteEvent(old.ID)
				}
			}
		}
		return true
	case r == nil:
		return false
	case ev.Kind == nostr.KindSimpleGroupLeaveRequest:
		r.leave(ev.PubKey)
	}
	return true
}

// roomReadable: ev is room id's and one of readers is in it (or wrote it).
// handled false: not a room's. g.mu held.
func (g *Groups) roomReadable(readers []nostr.PubKey, ev nostr.Event) (handled, ok bool) {
	r := g.rooms[groupID(ev)]
	if r == nil {
		return false, false
	}
	return true, slices.ContainsFunc(readers, func(pk nostr.PubKey) bool { return pk == ev.PubKey || r.has(pk) })
}
