package relay

import (
	"context"
	"testing"
	"time"

	"fiatjaf.com/nostr"

	"github.com/ErwanHeschung/ChatON/server/internal/community"
)

// Step 14c (spec § 9 and § 5): typing in a channel from who may write, to who
// may read, never stored; ephemeral gift wraps only for their recipient.
func TestTyping(t *testing.T) {
	alice, bob, carol := newUser(), newUser(), newUser()
	url := startRelay(t, alice, bob)
	a, b, c := connect(t, url, &alice), connect(t, url, &bob), connect(t, url, &carol)
	now := time.Now()
	typing := func(u user, ch string) nostr.Event {
		ev := nostr.Event{Kind: community.KindTyping, Tags: nostr.Tags{h(ch)}, CreatedAt: nostr.Timestamp(now.Unix())}
		_ = ev.Sign(u.sk)
		return ev
	}
	mustPublish(t, a, event(alice, nostr.KindSimpleGroupCreateGroup, nostr.Tags{h(communityID)}, now))
	mustPublish(t, a, channel(alice, channelID, "general", now))
	mustPublish(t, a, event(alice, nostr.KindSimpleGroupCreateInvite, nostr.Tags{h(communityID), {"code", "AB12CD34"}}, now))
	mustPublish(t, b, event(bob, nostr.KindSimpleGroupJoinRequest, nostr.Tags{h(communityID), {"code", "AB12CD34"}}, now))

	mustReject(t, c, typing(carol, channelID), "a non-member typing")
	mustReject(t, a, typing(alice, communityID), "typing in the community itself")
	withText := typing(alice, channelID)
	withText.Content = "x"
	_ = withText.Sign(alice.sk)
	mustReject(t, a, withText, "typing with content")

	// Bob, who reads the channel, gets it live; nothing is stored.
	ctx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
	defer cancel()
	live := subscribe(ctx, t, b, nostr.Filter{Kinds: []nostr.Kind{community.KindTyping}, Tags: nostr.TagMap{"h": {channelID}}})
	mustPublish(t, a, typing(alice, channelID))
	select {
	case ev := <-live.Events:
		if ev.PubKey != alice.pk {
			t.Fatalf("got typing from %s", ev.PubKey)
		}
	case <-ctx.Done():
		t.Fatal("bob didn't see alice typing")
	}
	if evs, _ := query(t, b, nostr.Filter{Kinds: []nostr.Kind{community.KindTyping}, Tags: nostr.TagMap{"h": {channelID}}}); len(evs) != 0 {
		t.Fatalf("typing was stored: %d", len(evs))
	}

	// An ephemeral gift wrap: for a local user, asked only by them.
	wrap := func(to nostr.PubKey) nostr.Event {
		ev := nostr.Event{Kind: KindEphemeralGiftWrap, Tags: nostr.Tags{{"p", to.Hex()}}, CreatedAt: nostr.Timestamp(now.Unix()), Content: "sealed"}
		_ = ev.Sign(newUser().sk)
		return ev
	}
	mustReject(t, c, wrap(carol.pk), "an ephemeral wrap for another instance's user")
	mustPublish(t, c, wrap(bob.pk))
	if _, closed := query(t, a, nostr.Filter{Kinds: []nostr.Kind{KindEphemeralGiftWrap}, Tags: nostr.TagMap{"p": {bob.pk.Hex()}}}); closed == "" {
		t.Fatal("alice may ask for bob's ephemeral wraps")
	}
}
