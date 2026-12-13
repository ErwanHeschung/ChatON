// Package relay is the instance's Nostr relay: khatru + bbolt + ChatON policies.
// Write policy: local users publish their profile and relay lists; anyone may
// drop a gift wrap for a local user. Gift wraps are only served to their
// recipient (NIP-42 auth), checked on the filter so it also covers live events.
// See spec/federation.md.
package relay

import (
	"context"
	"iter"
	"slices"
	"strings"
	"sync"
	"time"

	"fiatjaf.com/nostr"
	"fiatjaf.com/nostr/eventstore"
	"fiatjaf.com/nostr/khatru"
	"fiatjaf.com/nostr/khatru/policies"
	"fiatjaf.com/nostr/nip40"

	"github.com/ErwanHeschung/ChatON/server/internal/community"
	"github.com/ErwanHeschung/ChatON/server/internal/presence"
	"github.com/ErwanHeschung/ChatON/server/internal/rules"
)

// MaxQueryLimit caps each query; clients page with `until` (spec federation § 5).
const MaxQueryLimit = 500

// MaxFuture matches core's MAX_FUTURE_SECS (spec §6).
const MaxFuture = 15 * time.Minute

// KindDeviceLink carries device linking messages (spec protocol § 8). Ephemeral:
// khatru broadcasts it to current listeners and never stores it.
const KindDeviceLink nostr.Kind = 24135

// KindEphemeralGiftWrap: a gift wrap never stored, for typing in DMs (spec
// protocol § 5). Otherwise a 1059.
const KindEphemeralGiftWrap nostr.Kind = 21059

// MaxLinkContent bounds a device linking message (SPAKE2 message or encrypted key).
const MaxLinkContent = 4096

// Kinds accepted by this relay (spec §3). Group state (39000+) is only signed by the relay itself.
var acceptedKinds = append([]nostr.Kind{
	nostr.KindProfileMetadata,
	nostr.KindRelayListMetadata,
	nostr.KindDMRelayList,
	nostr.KindSimpleGroupList,
	nostr.KindMuteList, // my blocks, private content (spec protocol § 5)
	nostr.KindGiftWrap,
	KindEphemeralGiftWrap,
	community.KindTyping,
	KindDeviceLink,
	presence.Kind,
	nostr.KindApplicationSpecificData, // my presence status, for my devices (spec protocol § 12)
	KindKeyPackage,
}, community.ClientKinds...)

// KindKeyPackage: a device's MLS key package, to be added to DM rooms (spec protocol § 15).
const KindKeyPackage nostr.Kind = 30443

type Config struct {
	Name        string
	Description string
	// Blocked keys and rate limits (rules.yaml); nil: nothing blocked, default limits.
	Rules *rules.Store
	// Where the instance is (ISO 3166 alpha-2), as its admin says: NIP-11
	// relay_countries, for the clients' network map.
	Countries []string
}

// Directory is the part of the directory the relay needs.
type Directory interface {
	IsLocal(pubkey nostr.PubKey) bool
}

func New(cfg Config, db eventstore.Store, dir Directory, groups *community.Groups) *khatru.Relay {
	rl := khatru.NewRelay()
	rl.MaxMessageSize = community.MaxMessageSize
	rl.Info.Name = cfg.Name
	rl.Info.Description = cfg.Description
	rl.Info.RelayCountries = cfg.Countries
	rl.Info.Software = "https://github.com/ErwanHeschung/ChatON"
	rl.Info.SupportedNIPs = []any{1, 11, 17, 29, 42, 51, 59, 65} // what we actually do, not khatru's defaults

	rl.UseEventstore(db, MaxQueryLimit)
	// NIP-40: khatru deletes expired events hourly; until then, don't serve them.
	stored := rl.QueryStored
	rl.QueryStored = func(ctx context.Context, f nostr.Filter) iter.Seq[nostr.Event] {
		return func(yield func(nostr.Event) bool) {
			now := nostr.Now()
			for ev := range stored(ctx, f) {
				if exp := nip40.GetExpiration(ev.Tags); exp != -1 && exp <= now {
					continue
				}
				if !yield(ev) {
					return
				}
			}
		}
	}
	rl.Count = nil // counts would leak how many DMs someone receives (NIP-45 off)

	// Challenge right away so clients can authenticate before asking for their DMs.
	rl.OnConnect = khatru.RequestAuth

	if cfg.Rules == nil {
		cfg.Rules = rules.Fixed(&rules.Rules{Limits: rules.DefaultLimits})
	}
	limits := cfg.Rules.Get().Limits
	here := presence.New()
	rl.OnEvent = policies.SeqEvent(
		policies.PreventTimestampsInTheFuture(MaxFuture),
		rejectAmbiguousEscapes,
		rejectRumor,
		rejectExpired,
		policies.RestrictToSpecifiedKinds(false, acceptedKinds...),
		blocked(cfg.Rules),
		writePolicy(dir, groups, here),
		// Last: only events that passed count. Per IP (localhost is exempt).
		policies.EventIPRateLimiter(limits.EventsPerMinute, time.Minute, limits.EventsBurst),
		wrapsPerRecipient(limits.WrapsPerRecipientPerMinute),
		// Very last: it moves an MLS group's epoch (spec § 13).
		groups.CheckMLS,
	)
	rl.OnRequest = policies.SeqRequest(giftWrapsOnlyForRecipient, oneLinkChannel, groups.CheckFilter)
	groups.Bind(rl)
	bindPresence(rl, here, groups)
	rl.RejectConnection = policies.ConnectionRateLimiter(limits.ConnectionsPerMinute, time.Minute, limits.ConnectionsBurst)
	return rl
}

// rejectAmbiguousEscapes: fiatjaf.com/nostr doesn't escape U+0008 and U+000C when
// computing ids (NIP-01 does), so it would get the id of such an event wrong.
// ChatON clients never produce them (spec § 1): refuse them instead.
func rejectAmbiguousEscapes(_ context.Context, ev nostr.Event) (bool, string) {
	const ambiguous = "\b\f"
	if strings.ContainsAny(ev.Content, ambiguous) {
		return true, "invalid: U+0008 and U+000C are not accepted"
	}
	for _, tag := range ev.Tags {
		for _, v := range tag {
			if strings.ContainsAny(v, ambiguous) {
				return true, "invalid: U+0008 and U+000C are not accepted"
			}
		}
	}
	return false, ""
}

// NIP-40: an event already expired is never accepted.
func rejectExpired(_ context.Context, ev nostr.Event) (bool, string) {
	if exp := nip40.GetExpiration(ev.Tags); exp != -1 && exp <= nostr.Now() {
		return true, "invalid: already expired (NIP-40)"
	}
	return false, ""
}

// Kinds 14 and 15 are rumors: they only ever travel inside a seal (NIP-17, spec §5).
func rejectRumor(_ context.Context, ev nostr.Event) (bool, string) {
	if ev.Kind == nostr.KindDirectMessage || ev.Kind == nostr.KindFileMessage {
		return true, "invalid: kinds 14 and 15 must never be published, wrap them (NIP-17)"
	}
	return false, ""
}

func blocked(r *rules.Store) func(context.Context, nostr.Event) (bool, string) {
	return func(_ context.Context, ev nostr.Event) (bool, string) {
		if r.Get().Blocked(ev.PubKey) {
			return true, "blocked: this key is blocked on this instance"
		}
		return false, ""
	}
}

// wrapsPerRecipient caps the gift wraps one user gets per minute: their sender is
// a throwaway key, so this is the only brake on DM spam. Fixed one-minute windows.
func wrapsPerRecipient(perMinute int) func(context.Context, nostr.Event) (bool, string) {
	var mu sync.Mutex
	window := time.Now()
	counts := map[nostr.PubKey]int{}
	return func(_ context.Context, ev nostr.Event) (bool, string) {
		if ev.Kind != nostr.KindGiftWrap || perMinute <= 0 {
			return false, ""
		}
		pk, _ := recipient(ev)
		mu.Lock()
		defer mu.Unlock()
		if time.Since(window) > time.Minute {
			window, counts = time.Now(), map[nostr.PubKey]int{}
		}
		if counts[pk] >= perMinute {
			return true, "rate-limited: too many messages for this user, try again in a minute"
		}
		counts[pk]++
		return false, ""
	}
}

func writePolicy(dir Directory, groups *community.Groups, here *presence.Store) func(context.Context, nostr.Event) (bool, string) {
	return func(ctx context.Context, ev nostr.Event) (bool, string) {
		if ev.Kind == presence.Kind {
			return here.Check(ctx, ev, dir.IsLocal, groups.IsMember)
		}
		// From any key the community rules allow: members can come from any instance.
		if community.IsGroupKind(ev.Kind) {
			return groups.Check(ctx, ev)
		}
		// From any key: the new device has no account yet (spec protocol § 8).
		if ev.Kind == KindDeviceLink {
			if len(ev.Content) > MaxLinkContent {
				return true, "invalid: device link message too large"
			}
			if len(tagValues(ev, "c")) != 1 {
				return true, "invalid: device link message needs exactly one c tag"
			}
			return false, ""
		}
		if ev.Kind == community.KindTyping {
			h := tagValues(ev, "h")
			if len(h) != 1 || ev.Content != "" || !groups.CanInChannel(h[0], ev.PubKey, "send_messages") {
				return true, "restricted: you can't write in this channel"
			}
			return false, ""
		}
		if ev.Kind == nostr.KindGiftWrap || ev.Kind == KindEphemeralGiftWrap {
			if pk, ok := recipient(ev); !ok || !dir.IsLocal(pk) {
				return true, "restricted: recipient is not a user of this instance"
			}
			return false, ""
		}
		if !dir.IsLocal(ev.PubKey) {
			return true, "restricted: claim a handle on this instance first"
		}
		return false, ""
	}
}

// bindPresence keeps presence signals in memory and serves them: community ones
// only to members (spec protocol § 12).
func bindPresence(rl *khatru.Relay, here *presence.Store, groups *community.Groups) {
	readable := func(readers []nostr.PubKey, ev nostr.Event) bool {
		h := ev.Tags.Find("h")
		return h == nil || slices.ContainsFunc(readers, func(pk nostr.PubKey) bool { return groups.IsMember(h[1], pk) })
	}
	rl.OnEphemeralEvent = here.Put
	rl.OnDisconnect = here.Drop
	prevent := rl.PreventBroadcast
	rl.PreventBroadcast = func(ws *khatru.WebSocket, f nostr.Filter, ev nostr.Event) bool {
		if ev.Kind == presence.Kind {
			return !readable(ws.AuthedPublicKeys, ev)
		}
		// Typing: to who may read the channel (spec protocol § 9).
		if ev.Kind == community.KindTyping {
			h := ev.Tags.Find("h")
			return h == nil || !slices.ContainsFunc(ws.AuthedPublicKeys, func(pk nostr.PubKey) bool {
				return groups.CanInChannel(h[1], pk, "view_channel")
			})
		}
		return prevent != nil && prevent(ws, f, ev)
	}
	stored := rl.QueryStored
	rl.QueryStored = func(ctx context.Context, f nostr.Filter) iter.Seq[nostr.Event] {
		if !slices.Contains(f.Kinds, presence.Kind) {
			return stored(ctx, f)
		}
		readers := khatru.GetAllAuthed(ctx)
		return func(yield func(nostr.Event) bool) {
			for _, ev := range here.Query(f) {
				if readable(readers, ev) && !yield(ev) {
					return
				}
			}
			for ev := range stored(ctx, f) {
				if !yield(ev) {
					return
				}
			}
		}
	}
}

// giftWrapsOnlyForRecipient rejects any filter that could match a gift wrap
// unless the client is authenticated and asks only for its own (#p = itself).
// Filters, not query results, so live broadcasts are covered too.
func giftWrapsOnlyForRecipient(ctx context.Context, f nostr.Filter) (bool, string) {
	if len(f.Kinds) > 0 && !slices.Contains(f.Kinds, nostr.KindGiftWrap) && !slices.Contains(f.Kinds, KindEphemeralGiftWrap) {
		return false, ""
	}
	if len(khatru.GetAllAuthed(ctx)) == 0 {
		return true, "auth-required: gift wraps are only served to their recipient"
	}
	p := f.Tags["p"]
	if len(p) != 1 {
		return true, "restricted: you can only ask for gift wraps addressed to you"
	}
	if pk, err := nostr.PubKeyFromHex(p[0]); err != nil || !khatru.IsAuthed(ctx, pk) {
		return true, "restricted: you can only ask for gift wraps addressed to you"
	}
	return false, ""
}

// oneLinkChannel: asking for device link messages needs exactly one channel,
// so nobody can listen to every linking in progress.
func oneLinkChannel(_ context.Context, f nostr.Filter) (bool, string) {
	if slices.Contains(f.Kinds, KindDeviceLink) && len(f.Tags["c"]) != 1 {
		return true, "restricted: ask for exactly one device link channel (#c)"
	}
	return false, ""
}

func tagValues(ev nostr.Event, name string) []string {
	var values []string
	for t := range ev.Tags.FindAll(name) {
		values = append(values, t[1])
	}
	return values
}

func recipient(ev nostr.Event) (nostr.PubKey, bool) {
	if t := ev.Tags.Find("p"); t != nil {
		pk, err := nostr.PubKeyFromHex(t[1])
		return pk, err == nil
	}
	return nostr.ZeroPK, false
}
