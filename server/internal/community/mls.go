package community

import (
	"context"
	"slices"
	"strconv"

	"fiatjaf.com/nostr"
	"fiatjaf.com/nostr/nip29"
)

// Encrypted communities (spec § 13): the relay orders each MLS group's commits,
// one per epoch, and authorizes what they declare, without reading them.
const (
	KindMLSMessage nostr.Kind = 9011
	KindCommit     nostr.Kind = 9012
	KindGroupInfo  nostr.Kind = 9013
	// Read limit of the relay's connections: a group info carries the tree.
	MaxMessageSize = 1 << 20
)

// loadEpochs: each group's current epoch, from its stored commits (a new group
// deleted the older ones).
func (g *Groups) loadEpochs() {
	for ev := range g.query(nostr.Filter{Kinds: []nostr.Kind{KindGroupInfo, KindCommit}}, loadLimit) {
		id := groupID(ev)
		n, _ := epochOf(ev)
		if ev.Kind == KindCommit {
			n++
		}
		g.epochs[id] = max(g.epochs[id], n)
	}
}

func epochOf(ev nostr.Event) (uint64, error) {
	return strconv.ParseUint(tagValue(ev, "epoch"), 10, 64)
}

// inMLS: pk should be in the MLS group of group (c itself, or a private channel of c).
func (g *Groups) inMLS(c, group *nip29.Group, pk nostr.PubKey) bool {
	if group == c {
		return isMember(c, pk)
	}
	return g.perms(c, pk, group).Has("view_channel")
}

// CheckMLS decides on commits and group infos. It runs last of the write
// policies, as it moves the epoch: nothing may reject the event after it.
// ponytail: an event accepted here that then fails to save leaves a hole at
// that epoch; clients get past it by recreating the group (spec § 13).
func (g *Groups) CheckMLS(ctx context.Context, ev nostr.Event) (bool, string) {
	if ev.Kind != KindCommit && ev.Kind != KindGroupInfo {
		return false, ""
	}
	g.mu.Lock()
	defer g.mu.Unlock()
	id := groupID(ev)
	// Who should be in the group, who may add whom, who may start it over.
	var inGroup, mayAdd func(nostr.PubKey) bool
	var mayStart bool
	var startRule string
	if r := g.rooms[id]; r != nil {
		// A DM room (spec § 15): the owner adds the others.
		inGroup, mayAdd = r.has, r.has
		mayStart, startRule = ev.PubKey == r.owner, "restricted: only the room's owner starts its group"
	} else {
		group, c := g.groups[id], g.community(id)
		switch {
		case group == nil || c == nil:
			return reject("invalid: unknown group")
		case group != c && !g.private(c, group):
			return reject("invalid: a public channel uses its community's group")
		}
		inGroup = func(pk nostr.PubKey) bool { return g.inMLS(c, group, pk) }
		mayAdd = func(pk nostr.PubKey) bool { return pk == ev.PubKey }
		can := g.perms(c, ev.PubKey, group)
		mayStart = group == c && can.Has("manage_community") || group != c && (can.Has("manage_channels") || can.Has("manage_roles"))
		startRule = "restricted: a new group needs manage_community, or manage_channels or manage_roles in the channel"
	}
	if !inGroup(ev.PubKey) {
		return reject("restricted: you're not in this group")
	}
	n, err := epochOf(ev)
	if err != nil {
		return reject("invalid: bad epoch tag")
	}
	current, exists := g.epochs[id]

	if ev.Kind == KindGroupInfo {
		if n > 0 {
			if !exists || n != current {
				return reject("invalid: epoch %d isn't the current one", n)
			}
			g.forget(id, func(old nostr.Event) bool {
				o, _ := epochOf(old)
				return old.Kind == KindGroupInfo && o > 0 && o < n // epoch 0 marks the group
			})
			return false, ""
		}
		if !mayStart {
			return reject("%s", startRule)
		}
		g.forget(id, func(nostr.Event) bool { return true })
		g.epochs[id] = 0
		return false, ""
	}

	switch {
	case !exists:
		return reject("invalid: no group yet")
	case n < current:
		return reject("invalid: epoch taken")
	case n > current:
		return reject("invalid: epoch %d isn't the current one", n)
	}
	for t := range ev.Tags.FindAll("add") {
		pk, err := nostr.PubKeyFromHex(t[1])
		switch {
		case err != nil:
			return reject("invalid: bad add tag")
		case !mayAdd(pk):
			return reject("restricted: you can't add %s here", t[1])
		}
	}
	for t := range ev.Tags.FindAll("remove") {
		pk, err := nostr.PubKeyFromHex(t[1])
		switch {
		case err != nil:
			return reject("invalid: bad remove tag")
		case pk != ev.PubKey && inGroup(pk):
			return reject("restricted: %s is still in this group", t[1])
		}
	}
	g.epochs[id] = current + 1
	return false, ""
}

// forget deletes the stored commits and group infos of group id that drop says. g.mu held.
func (g *Groups) forget(id string, drop func(nostr.Event) bool) {
	f := nostr.Filter{Kinds: []nostr.Kind{KindCommit, KindGroupInfo}, Tags: nostr.TagMap{"h": {id}}}
	for _, ev := range slices.Collect(g.query(f, loadLimit)) {
		if drop(ev) {
			_ = g.store.DeleteEvent(ev.ID)
		}
	}
}
