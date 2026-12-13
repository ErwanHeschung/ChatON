package relay

import (
	"path/filepath"
	"strconv"
	"testing"
	"time"

	"fiatjaf.com/nostr"

	"github.com/ErwanHeschung/ChatON/server/internal/community"
)

// Step 13h (spec § 15): a DM room lives on its creator's relay, which keeps
// who is in it, serves it to them only and orders its commits.
func TestRooms(t *testing.T) {
	alice, bob, carol, dave := newUser(), newUser(), newUser(), newUser() // carol, dave: elsewhere
	path, key := filepath.Join(t.TempDir(), "r.bolt"), nostr.Generate()
	url, stop := serve(t, path, key, alice, bob)
	a, b, c, d := connect(t, url, &alice), connect(t, url, &bob), connect(t, url, &carol), connect(t, url, &dave)
	at := func(s int) time.Time { return time.Now().Add(time.Duration(s) * time.Second) }
	const room = "r0000000000r"
	list := func(u user, s int, who ...user) nostr.Event {
		tags := nostr.Tags{h(room)}
		for _, w := range who {
			tags = append(tags, nostr.Tag{"p", w.pk.Hex()})
		}
		return event(u, community.KindRoom, tags, at(s))
	}
	commit := func(u user, epoch int, tags ...nostr.Tag) nostr.Event {
		return event(u, community.KindCommit, append(nostr.Tags{h(room), {"epoch", strconv.Itoa(epoch)}}, tags...), at(0))
	}
	info := func(u user, epoch int) nostr.Event {
		return event(u, community.KindGroupInfo, nostr.Tags{h(room), {"epoch", strconv.Itoa(epoch)}}, at(0))
	}
	message := func(u user, k string) nostr.Event {
		return event(u, community.KindMLSMessage, nostr.Tags{h(room), {"k", k}}, at(0))
	}
	add := func(u user) nostr.Tag { return nostr.Tag{"add", u.pk.Hex()} }
	remove := func(u user) nostr.Tag { return nostr.Tag{"remove", u.pk.Hex()} }
	count := func(r *nostr.Relay, kind nostr.Kind) int {
		evs, _ := query(t, r, nostr.Filter{Kinds: []nostr.Kind{kind}, Tags: nostr.TagMap{"h": {room}}})
		return len(evs)
	}

	// Created by a local user, who is in it; members from anywhere.
	mustReject(t, c, list(carol, 0, carol, alice), "a room from another instance's user")
	mustReject(t, a, list(alice, 0, bob, carol), "a room without its owner")
	mustReject(t, a, list(alice, 0, alice), "a room of one")
	mustReject(t, a, event(alice, community.KindRoom, nostr.Tags{h(room), {"p", alice.pk.Hex()}, {"p", carol.pk.Hex()}, {"p", carol.pk.Hex()}}, at(0)), "a repeated member")
	mustPublish(t, a, list(alice, 0, alice, carol))
	mustReject(t, b, list(bob, 1, bob, carol), "a list from who isn't the owner")
	mustReject(t, a, event(alice, nostr.KindSimpleGroupCreateGroup, nostr.Tags{h(room)}, at(0)), "a community on a room's id")

	// The owner starts the group and adds the others; one commit per epoch.
	mustReject(t, c, info(carol, 0), "a new group from who isn't the owner")
	mustPublish(t, a, info(alice, 0))
	mustReject(t, a, commit(alice, 0, add(alice), add(dave)), "adding who isn't in the room")
	mustPublish(t, a, commit(alice, 0, add(alice), add(carol)))
	mustReject(t, c, commit(carol, 0), "a taken epoch")
	mustPublish(t, c, commit(carol, 1, remove(carol), add(carol))) // a new device of hers

	// Messages: from members, a 14, a 15 or a disappearing-messages timer.
	mustPublish(t, c, message(carol, "14"))
	mustPublish(t, a, message(alice, "15"))
	mustPublish(t, a, message(alice, "9018"))
	mustReject(t, c, message(carol, "9"), "a community message in a room")
	mustReject(t, d, message(dave, "14"), "a message from who isn't in the room")
	mustReject(t, c, event(carol, nostr.KindSimpleGroupPutUser, nostr.Tags{h(room), {"p", dave.pk.Hex()}}, at(0)), "a community event in a room")

	// Read by members only.
	if n := count(c, community.KindMLSMessage); n != 3 {
		t.Fatalf("a member reads %d messages, want 3", n)
	}
	for _, r := range []*nostr.Relay{b, d, connect(t, url, nil)} {
		if n := count(r, community.KindMLSMessage) + count(r, community.KindRoom); n != 0 {
			t.Fatalf("an outsider reads %d room events", n)
		}
	}

	// The owner adds Bob; Carol leaves, and can be removed from the group.
	mustReject(t, a, list(alice, -5, alice, carol, bob), "a list older than the current one")
	mustPublish(t, a, list(alice, 1, alice, carol, bob))
	if n := count(b, community.KindRoom); n != 1 {
		t.Fatalf("bob reads %d lists, want the latest only", n)
	}
	mustPublish(t, a, commit(alice, 2, add(bob)))
	mustReject(t, b, commit(bob, 3, remove(carol)), "removing who is still in")
	mustPublish(t, c, event(carol, nostr.KindSimpleGroupLeaveRequest, nostr.Tags{h(room)}, at(2)))
	mustReject(t, c, message(carol, "14"), "a message after leaving")
	mustPublish(t, b, commit(bob, 3, remove(carol)))

	// It all survives a restart.
	stop()
	url, _ = serve(t, path, key, alice, bob)
	a, b, c = connect(t, url, &alice), connect(t, url, &bob), connect(t, url, &carol)
	mustReject(t, c, message(carol, "14"), "a message from who left, after a restart")
	mustReject(t, b, commit(bob, 3), "a taken epoch, after a restart")
	mustPublish(t, b, commit(bob, 4))
	mustPublish(t, b, message(bob, "14"))
	mustReject(t, b, list(bob, 3, bob, alice), "the owner, after a restart")
}
