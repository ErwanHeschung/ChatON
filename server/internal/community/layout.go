package community

import (
	"errors"
	"fmt"
	"regexp"
	"slices"
	"strconv"

	"fiatjaf.com/nostr"
	"fiatjaf.com/nostr/nip29"
)

// Limits of spec § 9, Salons et catégories.
const (
	maxChannels   = 500
	maxCategories = 50
	maxSlowmode   = 21600
	maxUserLimit  = 99
	// Clients seal names and topics with the community's metadata key (spec § 13):
	// 100 and 1024 bytes once sealed in NIP-44 v2, base64.
	maxName      = 260
	maxTopic     = 1456
	maxOverrides = 100
	// A community's emoji (spec § 9, Emojis de la communauté), sealed: name, image URL.
	maxEmoji = 50
	// A community's rules, and its automod list: 2000 bytes, sealed.
	maxRules = 2768
)

// channelPerms: the permissions a channel's overrides may name (spec § 9, scope « salon »).
var channelPerms = permsOf([]string{
	"manage_channels", "manage_roles", "manage_messages", "mention_everyone", "view_channel", "send_messages",
	"attach_files", "add_reactions", "connect", "speak", "stream", "mute_members", "move_members",
})

var categoryRe = regexp.MustCompile(`^[a-z0-9_-]{1,32}$`)

// Category groups channels of a community.
type Category struct{ ID, Name string }

// Emoji of a community (NIP-30), both values sealed with its metadata key.
type Emoji struct{ Name, URL string }

// layout is what the library drops from a 39000. A community: its categories
// and the one each channel sits in. A channel: slow mode, user limit, overrides.
type layout struct {
	Categories []Category
	In         map[string]string // channel → category id
	Slowmode   int
	UserLimit  int
	Overrides  []Override
	Emoji      []Emoji
	Rules      string
	Automod    string
	Listing    Listing
	Forum      bool // a forum channel: posts with a subject, replies in their thread
}

// Listing is a community's entry in the instance's directory (spec § 9, Annuaire), in clear.
type Listing struct{ Name, About, Invite string }

// channelLayout: what a channel keeps from its 9007 or 9002.
func channelLayout(tags nostr.Tags) *layout {
	l := parseLayout(tags)
	return &layout{In: map[string]string{}, Slowmode: l.Slowmode, UserLimit: l.UserLimit, Overrides: l.Overrides, Forum: l.Forum}
}

func parseLayout(tags nostr.Tags) *layout {
	l := &layout{In: map[string]string{}, Overrides: ParseOverrides(tags)}
	for _, t := range tags {
		switch {
		case len(t) >= 3 && t[0] == "category":
			l.Categories = append(l.Categories, Category{t[1], t[2]})
		case len(t) >= 3 && t[0] == "child" && t[2] != "":
			l.In[t[1]] = t[2]
		case len(t) >= 2 && t[0] == "slowmode":
			l.Slowmode, _ = strconv.Atoi(t[1])
		case len(t) >= 2 && t[0] == "user_limit":
			l.UserLimit, _ = strconv.Atoi(t[1])
		case len(t) >= 2 && t[0] == "rules":
			l.Rules = t[1]
		case len(t) >= 2 && t[0] == "automod":
			l.Automod = t[1]
		case len(t) >= 4 && t[0] == "directory":
			l.Listing = Listing{t[1], t[2], t[3]}
		case len(t) >= 1 && t[0] == "forum":
			l.Forum = true
		case len(t) >= 3 && t[0] == "emoji":
			l.Emoji = append(l.Emoji, Emoji{t[1], t[2]})
		}
	}
	return l
}

func (l *layout) has(category string) bool {
	return slices.ContainsFunc(l.Categories, func(c Category) bool { return c.ID == category })
}

// placed: where each of children sits, only in categories that exist.
func (l *layout) placed(children []string) map[string]string {
	out := map[string]string{}
	for _, ch := range children {
		if cat := l.In[ch]; cat != "" && l.has(cat) {
			out[ch] = cat
		}
	}
	return out
}

// tags of a community's layout: categories, and child tags with their category.
func (l *layout) apply(meta *nostr.Event) {
	for i, t := range meta.Tags {
		if len(t) == 2 && t[0] == "child" && l.In[t[1]] != "" {
			meta.Tags[i] = nostr.Tag{"child", t[1], l.In[t[1]]}
		}
	}
	for _, c := range l.Categories {
		meta.Tags = append(meta.Tags, nostr.Tag{"category", c.ID, c.Name})
	}
	for _, e := range l.Emoji {
		meta.Tags = append(meta.Tags, nostr.Tag{"emoji", e.Name, e.URL})
	}
	if l.Rules != "" {
		meta.Tags = append(meta.Tags, nostr.Tag{"rules", l.Rules})
	}
	if l.Automod != "" {
		meta.Tags = append(meta.Tags, nostr.Tag{"automod", l.Automod})
	}
	if l.Listing != (Listing{}) {
		meta.Tags = append(meta.Tags, nostr.Tag{"directory", l.Listing.Name, l.Listing.About, l.Listing.Invite})
	}
	if l.Forum {
		meta.Tags = append(meta.Tags, nostr.Tag{"forum"})
	}
	if l.Slowmode > 0 {
		meta.Tags = append(meta.Tags, nostr.Tag{"slowmode", strconv.Itoa(l.Slowmode)})
	}
	if l.UserLimit > 0 {
		meta.Tags = append(meta.Tags, nostr.Tag{"user_limit", strconv.Itoa(l.UserLimit)})
	}
	for _, o := range l.Overrides {
		kind := "deny"
		if o.Allow {
			kind = "allow"
		}
		meta.Tags = append(meta.Tags, append(nostr.Tag{kind, o.Target}, o.Perms.Names()...))
	}
}

// overrides of a channel's layout, never nil: nil means "the community" to Effective.
func (l *layout) overrides() []Override {
	if l.Overrides == nil {
		return []Override{}
	}
	return l.Overrides
}

// checkEmoji: how many, how long once sealed; the names are the clients' to check.
func checkEmoji(emoji []Emoji) error {
	if len(emoji) > maxEmoji {
		return fmt.Errorf("invalid: %d emoji at most", maxEmoji)
	}
	for _, e := range emoji {
		if e.Name == "" || len(e.Name) > maxName || e.URL == "" || len(e.URL) > maxTopic {
			return errors.New("invalid: an emoji has a name and an image URL")
		}
	}
	return nil
}

// checkOverrideTags: a channel's allow and deny tags, on their own.
func checkOverrideTags(tags nostr.Tags) error {
	seen := map[string]bool{}
	for _, t := range tags {
		if len(t) == 0 || (t[0] != "allow" && t[0] != "deny") {
			continue
		}
		switch {
		case len(t) < 2:
			return errors.New("invalid: an override names its target")
		case seen[t[0]+t[1]]:
			return fmt.Errorf("invalid: two %s for %q", t[0], t[1])
		case len(seen) >= maxOverrides:
			return fmt.Errorf("invalid: %d overrides at most", maxOverrides)
		case permsOf(t[2:])&^channelPerms != 0:
			return fmt.Errorf("invalid: %v aren't channel permissions", (permsOf(t[2:]) &^ channelPerms).Names())
		}
		seen[t[0]+t[1]] = true
	}
	return nil
}

// changedOverrides: per target, the permissions added to or taken from its allow or deny.
func changedOverrides(old, next []Override) map[string]Perms {
	sides := func(os []Override) map[string][2]Perms {
		m := map[string][2]Perms{}
		for _, o := range os {
			s := m[o.Target]
			if o.Allow {
				s[0] |= o.Perms
			} else {
				s[1] |= o.Perms
			}
			m[o.Target] = s
		}
		return m
	}
	a, b := sides(old), sides(next)
	out := map[string]Perms{}
	for _, m := range []map[string][2]Perms{a, b} {
		for target := range m {
			if d := a[target][0] ^ b[target][0] | a[target][1] ^ b[target][1]; d != 0 {
				out[target] = d
			}
		}
	}
	return out
}

// checkCategories: a community 9002's categories, and child tags naming only those.
func checkCategories(tags nostr.Tags) error {
	seen := map[string]bool{}
	for t := range tags.FindAll("category") {
		switch {
		case len(t) < 3 || !categoryRe.MatchString(t[1]):
			return errors.New("invalid: a category id is 1 to 32 characters a-z 0-9 _ -")
		case seen[t[1]]:
			return fmt.Errorf("invalid: category %q twice", t[1])
		case t[2] == "" || len(t[2]) > maxName:
			return errors.New("invalid: a category's name is 1 to 260 bytes")
		}
		seen[t[1]] = true
	}
	if len(seen) > maxCategories {
		return fmt.Errorf("invalid: %d categories at most", maxCategories)
	}
	for t := range tags.FindAll("child") {
		if len(t) >= 3 && t[2] != "" && !seen[t[2]] {
			return fmt.Errorf("invalid: unknown category %q", t[2])
		}
	}
	return nil
}

// checkChannel: a channel's 9007 (group nil) or 9002; forum: the channel is one.
func checkChannel(ev nostr.Event, group *nip29.Group, forum bool) error {
	if name := tagValue(ev, "name"); name == "" || len(name) > maxName {
		return errors.New("invalid: a channel's name is 1 to 260 bytes")
	}
	if len(tagValue(ev, "about")) > maxTopic {
		return errors.New("invalid: a topic is 1456 bytes at most")
	}
	if group != nil && (ev.Tags.Has("livekit") != group.LiveKit || ev.Tags.Has("forum") != forum) {
		return errors.New("invalid: a channel's type is set when it's created")
	}
	if ev.Tags.Has("livekit") && ev.Tags.Has("forum") {
		return errors.New("invalid: a voice channel is not a forum")
	}
	if t := ev.Tags.Find("slowmode"); t != nil {
		if n, err := strconv.Atoi(t[1]); err != nil || n < 0 || n > maxSlowmode {
			return fmt.Errorf("invalid: slow mode is 0 to %d seconds", maxSlowmode)
		}
	}
	if err := checkOverrideTags(ev.Tags); err != nil {
		return err
	}
	if t := ev.Tags.Find("user_limit"); t != nil {
		if n, err := strconv.Atoi(t[1]); err != nil || n < 1 || n > maxUserLimit {
			return fmt.Errorf("invalid: a user limit is 1 to %d", maxUserLimit)
		}
	}
	return nil
}

// arrange: the channels of given in its order (unknown ones and repeats
// dropped), then those of current it missed. Channels come and go by 9007
// and 9008 only: a client that hasn't seen a new one yet doesn't erase it.
func arrange(current, given []string) []string {
	out := make([]string, 0, len(current))
	for _, ch := range given {
		if slices.Contains(current, ch) && !slices.Contains(out, ch) {
			out = append(out, ch)
		}
	}
	for _, ch := range current {
		if !slices.Contains(out, ch) {
			out = append(out, ch)
		}
	}
	return out
}

func childIDs(tags nostr.Tags) []string {
	var ids []string
	for t := range tags.FindAll("child") {
		ids = append(ids, t[1])
	}
	return ids
}
