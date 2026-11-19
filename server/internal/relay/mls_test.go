package relay

import (
	"path/filepath"
	"strconv"
	"testing"
	"time"

	"fiatjaf.com/nostr"

	"github.com/ErwanHeschung/ChatON/server/internal/community"
)

// Step 13b (spec § 13): the relay orders each MLS group's commits, one per
// epoch, and only lets them add their author and remove who has to go.
func TestMLS(t *testing.T) {
	alice, bob, carol := newUser(), newUser(), newUser()
	path, key := filepath.Join(t.TempDir(), "r.bolt"), nostr.Generate()
	url, stop := serve(t, path, key, alice, bob, carol)
	a, b, c := connect(t, url, &alice), connect(t, url, &bob), connect(t, url, &carol)
	at := func(s int) time.Time { return time.Now().Add(time.Duration(s) * time.Second) }
	const staff, general = "s0000000000s", "g0000000000g"
	commit := func(u user, group string, epoch int, tags ...nostr.Tag) nostr.Event {
		return event(u, community.KindCommit, append(nostr.Tags{h(group), {"epoch", strconv.Itoa(epoch)}}, tags...), at(0))
	}
	info := func(u user, group string, epoch int) nostr.Event {
		return event(u, community.KindGroupInfo, nostr.Tags{h(group), {"epoch", strconv.Itoa(epoch)}}, at(0))
	}
	add := func(u user) nostr.Tag { return nostr.Tag{"add", u.pk.Hex()} }
	remove := func(u user) nostr.Tag { return nostr.Tag{"remove", u.pk.Hex()} }
	count := func(r *nostr.Relay, kind nostr.Kind, group string) int {
		evs, _ := query(t, r, nostr.Filter{Kinds: []nostr.Kind{kind}, Tags: nostr.TagMap{"h": {group}}})
		return len(evs)
	}

	mustPublish(t, a, event(alice, nostr.KindSimpleGroupCreateGroup, nostr.Tags{h(communityID)}, at(0)))
	mustPublish(t, a, event(alice, nostr.KindSimpleGroupCreateInvite, nostr.Tags{h(communityID), {"code", "AB12CD34"}}, at(0)))
	mustPublish(t, b, event(bob, nostr.KindSimpleGroupJoinRequest, nostr.Tags{h(communityID), {"code", "AB12CD34"}}, at(0)))
	mustPublish(t, c, event(carol, nostr.KindSimpleGroupJoinRequest, nostr.Tags{h(communityID), {"code", "AB12CD34"}}, at(0)))

	// A new group: from who may manage the community.
	mustReject(t, b, commit(bob, communityID, 0, add(bob)), "a commit before the group")
	mustReject(t, b, info(bob, communityID, 0), "a new group without manage_community")
	mustPublish(t, a, info(alice, communityID, 0))

	// One commit per epoch; one only adds oneself.
	mustReject(t, b, commit(bob, communityID, 0, add(alice)), "adding someone else")
	mustPublish(t, b, commit(bob, communityID, 0, add(bob)))
	mustReject(t, c, commit(carol, communityID, 0, add(carol)), "a second commit at epoch 0 (taken)")
	mustReject(t, c, commit(carol, communityID, 2, add(carol)), "a commit ahead of the epoch")
	mustPublish(t, c, commit(carol, communityID, 1, add(carol)))
	// One removes only oneself, or who has to go.
	mustReject(t, b, commit(bob, communityID, 2, remove(carol)), "removing a member")
	mustPublish(t, a, event(alice, nostr.KindSimpleGroupRemoveUser, nostr.Tags{h(communityID), {"p", carol.pk.Hex()}}, at(1)))
	mustReject(t, c, commit(carol, communityID, 2), "a commit from a removed member")
	mustPublish(t, b, commit(bob, communityID, 2, remove(carol)))
	mustPublish(t, b, commit(bob, communityID, 3, remove(bob), add(bob))) // a new device of his
	if n := count(c, community.KindCommit, communityID); n != 0 {
		t.Fatalf("a removed member reads %d commits", n)
	}
	if n := count(b, community.KindCommit, communityID); n != 4 {
		t.Fatalf("a member reads %d commits, want 4", n)
	}

	// Group infos: at the current epoch only, the older ones go.
	mustReject(t, b, info(bob, communityID, 3), "a group info behind")
	mustPublish(t, b, info(bob, communityID, 4))
	mustPublish(t, b, commit(bob, communityID, 4))
	mustPublish(t, b, info(bob, communityID, 5))
	if n := count(b, community.KindGroupInfo, communityID); n != 2 {
		t.Fatalf("%d group infos, want the first and the current one", n)
	}

	// Channels: a public one has no group; a private one, for who sees it.
	mustPublish(t, a, channel(alice, general, "général", at(2)))
	mustReject(t, a, info(alice, general, 0), "a group for a public channel")
	mustPublish(t, a, channel(alice, staff, "staff", at(2), nostr.Tag{"deny", "everyone", "view_channel"}))
	mustReject(t, b, info(bob, staff, 0), "a private channel's group without manage_channels")
	mustPublish(t, a, info(alice, staff, 0))
	mustReject(t, b, commit(bob, staff, 0, add(bob)), "joining a private channel's group without view_channel")
	if n := count(b, community.KindGroupInfo, staff); n != 0 {
		t.Fatalf("bob reads %d group infos of a channel he can't see", n)
	}

	// Epochs survive a restart.
	stop()
	url, _ = serve(t, path, key, alice, bob, carol)
	a, b = connect(t, url, &alice), connect(t, url, &bob)
	mustReject(t, b, commit(bob, communityID, 4), "a taken epoch, after a restart")
	mustPublish(t, b, commit(bob, communityID, 5))

	// Recreating the group starts over.
	mustPublish(t, a, info(alice, communityID, 0))
	if n, m := count(b, community.KindCommit, communityID), count(b, community.KindGroupInfo, communityID); n != 0 || m != 1 {
		t.Fatalf("after a new group: %d commits and %d group infos, want 0 and 1", n, m)
	}
	mustPublish(t, b, commit(bob, communityID, 0, add(bob)))
}
