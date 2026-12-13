package relay

import (
	"context"
	"net/http/httptest"
	"path/filepath"
	"strconv"
	"strings"
	"sync"
	"testing"
	"time"

	"fiatjaf.com/nostr"
	"fiatjaf.com/nostr/eventstore/boltdb"

	"github.com/ErwanHeschung/ChatON/server/internal/community"
	"github.com/ErwanHeschung/ChatON/server/internal/rules"
)

type fakeDir map[nostr.PubKey]bool

func (d fakeDir) IsLocal(pk nostr.PubKey) bool { return d[pk] }

type user struct {
	sk nostr.SecretKey
	pk nostr.PubKey
}

func newUser() user {
	sk := nostr.Generate()
	return user{sk, sk.Public()}
}

// startRelay runs a relay where the given users hold a handle.
func startRelay(t *testing.T, locals ...user) string {
	t.Helper()
	url, _ := serve(t, filepath.Join(t.TempDir(), "r.bolt"), nostr.Generate(), locals...)
	return url
}

// serve runs a relay on the bbolt file at path; stop closes it so it can be reopened.
func serve(t *testing.T, path string, key nostr.SecretKey, locals ...user) (url string, stop func()) {
	t.Helper()
	return serveRules(t, path, key, nil, nil, locals...)
}

// serveRules: serve with instance rules (nil: none) and a NIP-05 verifier.
func serveRules(t *testing.T, path string, key nostr.SecretKey, r *rules.Store, v community.Verifier, locals ...user) (url string, stop func()) {
	t.Helper()
	db := &boltdb.BoltBackend{Path: path}
	if err := db.Init(); err != nil {
		t.Fatal(err)
	}
	dir := fakeDir{}
	for _, u := range locals {
		dir[u.pk] = true
	}
	groups, err := community.New(key, "ws://test", db, dir)
	if err != nil {
		t.Fatal(err)
	}
	if r != nil {
		groups.UseRules(r, v)
	}
	srv := httptest.NewServer(New(Config{Name: "test", Rules: r}, db, dir, groups))
	stop = sync.OnceFunc(func() { srv.Close(); db.Close() })
	t.Cleanup(stop)
	return "ws" + strings.TrimPrefix(srv.URL, "http"), stop
}

// connect opens a connection, authenticated as u (NIP-42) unless u is nil.
func connect(t *testing.T, url string, u *user) *nostr.Relay {
	t.Helper()
	ctx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
	defer cancel()
	r, err := nostr.RelayConnect(ctx, url, nostr.RelayOptions{})
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { r.Close() })
	if u == nil {
		return r
	}
	// The challenge arrives right after connecting: retry until it's there.
	for {
		err = r.Auth(ctx, func(_ context.Context, ev *nostr.Event) error { return ev.Sign(u.sk) })
		if err == nil {
			return r
		}
		if ctx.Err() != nil {
			t.Fatalf("auth: %v", err)
		}
		time.Sleep(20 * time.Millisecond)
	}
}

func event(u user, kind nostr.Kind, tags nostr.Tags, at time.Time) nostr.Event {
	ev := nostr.Event{Kind: kind, Tags: tags, CreatedAt: nostr.Timestamp(at.Unix()), Content: "x"}
	_ = ev.Sign(u.sk)
	return ev
}

func publish(t *testing.T, r *nostr.Relay, ev nostr.Event) error {
	t.Helper()
	ctx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
	defer cancel()
	return r.Publish(ctx, ev)
}

func TestWritePolicy(t *testing.T) {
	alice, bob, stranger, ephemeral := newUser(), newUser(), newUser(), newUser()
	url := startRelay(t, alice, bob)
	r := connect(t, url, nil)
	now := time.Now()

	accepted := map[string]nostr.Event{
		"local profile":           event(alice, nostr.KindProfileMetadata, nil, now),
		"local relay list":        event(alice, nostr.KindRelayListMetadata, nostr.Tags{{"r", "wss://x"}}, now),
		"local DM relay list":     event(bob, nostr.KindDMRelayList, nostr.Tags{{"relay", "wss://x"}}, now),
		"gift wrap to local user": event(ephemeral, nostr.KindGiftWrap, nostr.Tags{{"p", bob.pk.Hex()}}, now.Add(-24*time.Hour)),
	}
	for name, ev := range accepted {
		if err := publish(t, r, ev); err != nil {
			t.Errorf("%s: rejected: %v", name, err)
		}
	}

	backspace := event(alice, nostr.KindProfileMetadata, nil, now)
	backspace.Content = "a\bb"
	_ = backspace.Sign(alice.sk)
	formFeed := event(alice, nostr.KindProfileMetadata, nostr.Tags{{"name", "a\fb"}}, now)

	rejected := map[string]nostr.Event{
		"U+0008 in content":       backspace,
		"U+000C in a tag":         formFeed,
		"stranger profile":        event(stranger, nostr.KindProfileMetadata, nil, now),
		"gift wrap to non-local":  event(ephemeral, nostr.KindGiftWrap, nostr.Tags{{"p", stranger.pk.Hex()}}, now),
		"bare rumor (kind 14)":    event(alice, nostr.KindDirectMessage, nostr.Tags{{"p", bob.pk.Hex()}}, now),
		"bare file rumor (15)":    event(alice, nostr.KindFileMessage, nostr.Tags{{"p", bob.pk.Hex()}}, now),
		"text note (kind 1)":      event(alice, nostr.KindTextNote, nil, now),
		"1 hour in the future":    event(alice, nostr.KindProfileMetadata, nil, now.Add(time.Hour)),
		"gift wrap without p tag": event(ephemeral, nostr.KindGiftWrap, nil, now),
	}
	for name, ev := range rejected {
		if err := publish(t, r, ev); err == nil {
			t.Errorf("%s: accepted, want rejected", name)
		}
	}
}

// query subscribes with filter and returns the stored events, or the CLOSED reason.
func query(t *testing.T, r *nostr.Relay, filter nostr.Filter) (evs []nostr.Event, closed string) {
	t.Helper()
	ctx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
	defer cancel()
	sub, err := r.Subscribe(ctx, filter, nostr.SubscriptionOptions{})
	if err != nil {
		t.Fatal(err)
	}
	defer sub.Unsub()
	for {
		select {
		case ev := <-sub.Events:
			evs = append(evs, ev)
		case <-sub.EndOfStoredEvents:
			return evs, ""
		case reason := <-sub.ClosedReason:
			return evs, reason
		case <-ctx.Done():
			t.Fatal("no EOSE nor CLOSED")
		}
	}
}

func TestGiftWrapsOnlyServedToRecipient(t *testing.T) {
	bob, carol, ephemeral := newUser(), newUser(), newUser()
	url := startRelay(t, bob, carol)
	gift := event(ephemeral, nostr.KindGiftWrap, nostr.Tags{{"p", bob.pk.Hex()}}, time.Now())
	if err := publish(t, connect(t, url, nil), gift); err != nil {
		t.Fatal(err)
	}
	forBob := nostr.Filter{Kinds: []nostr.Kind{nostr.KindGiftWrap}, Tags: nostr.TagMap{"p": {bob.pk.Hex()}}}

	if evs, closed := query(t, connect(t, url, &bob), forBob); len(evs) != 1 || closed != "" {
		t.Errorf("bob: got %d events, closed %q; want 1", len(evs), closed)
	}

	cases := []struct {
		name   string
		u      *user
		filter nostr.Filter
		want   string // CLOSED reason prefix
	}{
		{"anonymous", nil, forBob, "auth-required:"},
		{"carol asks for bob's", &carol, forBob, "restricted:"},
		{"carol, no #p", &carol, nostr.Filter{Kinds: []nostr.Kind{nostr.KindGiftWrap}}, "restricted:"},
		{"carol, no kinds", &carol, nostr.Filter{Tags: nostr.TagMap{"p": {bob.pk.Hex()}}}, "restricted:"},
		{"carol, bob and herself", &carol, nostr.Filter{Kinds: []nostr.Kind{nostr.KindGiftWrap}, Tags: nostr.TagMap{"p": {carol.pk.Hex(), bob.pk.Hex()}}}, "restricted:"},
	}
	for _, c := range cases {
		evs, closed := query(t, connect(t, url, c.u), c.filter)
		if len(evs) != 0 || !strings.HasPrefix(closed, c.want) {
			t.Errorf("%s: got %d events, closed %q; want 0, %q", c.name, len(evs), closed, c.want)
		}
	}

	// Profiles stay public, no auth needed.
	if _, closed := query(t, connect(t, url, nil), nostr.Filter{Kinds: []nostr.Kind{nostr.KindProfileMetadata}}); closed != "" {
		t.Errorf("anonymous profile query closed: %q", closed)
	}
}

func TestDeviceLinkMessages(t *testing.T) {
	alice, newDevice := newUser(), newUser() // newDevice: throwaway key, no handle
	url := startRelay(t, alice)
	channel := nostr.Tags{{"c", "0f0f"}}
	onChannel := nostr.Filter{Kinds: []nostr.Kind{KindDeviceLink}, Tags: nostr.TagMap{"c": {"0f0f"}}}

	// Device A listens on the channel; the new device (no account) talks on it.
	ctx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
	defer cancel()
	sub, err := connect(t, url, nil).Subscribe(ctx, onChannel, nostr.SubscriptionOptions{})
	if err != nil {
		t.Fatal(err)
	}
	<-sub.EndOfStoredEvents
	link := event(newDevice, KindDeviceLink, channel, time.Now())
	if err := publish(t, connect(t, url, nil), link); err != nil {
		t.Fatalf("link message from a key without handle rejected: %v", err)
	}
	select {
	case got := <-sub.Events:
		if got.ID != link.ID {
			t.Fatalf("got %s, want %s", got.ID, link.ID)
		}
	case <-ctx.Done():
		t.Fatal("listener got nothing")
	}

	// Ephemeral: a later subscriber finds nothing stored.
	if evs, closed := query(t, connect(t, url, nil), onChannel); len(evs) != 0 || closed != "" {
		t.Errorf("stored link messages: %d, closed %q", len(evs), closed)
	}

	r := connect(t, url, nil)
	big := event(newDevice, KindDeviceLink, channel, time.Now())
	big.Content = strings.Repeat("x", MaxLinkContent+1)
	_ = big.Sign(newDevice.sk)
	for name, ev := range map[string]nostr.Event{
		"no c tag":   event(newDevice, KindDeviceLink, nil, time.Now()),
		"two c tags": event(newDevice, KindDeviceLink, nostr.Tags{{"c", "a"}, {"c", "b"}}, time.Now()),
		"too large":  big,
	} {
		if err := publish(t, r, ev); err == nil {
			t.Errorf("%s: accepted, want rejected", name)
		}
	}

	for name, f := range map[string]nostr.Filter{
		"no #c":      {Kinds: []nostr.Kind{KindDeviceLink}},
		"several #c": {Kinds: []nostr.Kind{KindDeviceLink}, Tags: nostr.TagMap{"c": {"a", "b"}}},
	} {
		if _, closed := query(t, connect(t, url, nil), f); !strings.HasPrefix(closed, "restricted:") {
			t.Errorf("%s: closed %q, want restricted", name, closed)
		}
	}
}

// NIP-40 (spec protocol § 5, Messages éphémères): refused once expired, not served after.
func TestExpiration(t *testing.T) {
	bob, ephemeral := newUser(), newUser()
	url := startRelay(t, bob)
	r := connect(t, url, nil)
	at := func(d time.Duration) string { return strconv.FormatInt(time.Now().Add(d).Unix(), 10) }
	wrap := func(exp string) nostr.Event {
		return event(ephemeral, nostr.KindGiftWrap, nostr.Tags{{"p", bob.pk.Hex()}, {"expiration", exp}}, time.Now())
	}
	if err := publish(t, r, wrap(at(-time.Second))); err == nil || !strings.Contains(err.Error(), "expired") {
		t.Errorf("expired wrap: got %v, want refused", err)
	}
	if err := publish(t, r, wrap(at(2*time.Second))); err != nil {
		t.Fatal(err)
	}
	forBob := nostr.Filter{Kinds: []nostr.Kind{nostr.KindGiftWrap}, Tags: nostr.TagMap{"p": {bob.pk.Hex()}}}
	if evs, _ := query(t, connect(t, url, &bob), forBob); len(evs) != 1 {
		t.Fatalf("before it expires: got %d, want 1", len(evs))
	}
	time.Sleep(3 * time.Second)
	if evs, _ := query(t, connect(t, url, &bob), forBob); len(evs) != 0 {
		t.Errorf("after it expired: got %d, want 0", len(evs))
	}
}
