package community

import (
	"encoding/json"
	"errors"
	"net/http"
	"slices"
	"strings"
)

// DirectoryPath lists the communities shown in this instance's directory (spec § 9, Annuaire).
const DirectoryPath = "/.well-known/chaton/communities"

// checkListing: a name, a short about, and a lasting invite of community id here.
func (g *Groups) checkListing(id string, l Listing) error {
	if l.Name == "" || len(l.Name) > 64 || len(l.About) > 500 {
		return errors.New("invalid: a listing has a name of 1 to 64 bytes and an about of 500 at most")
	}
	if g.listedInvite(id, l.Invite) == nil {
		return errors.New("invalid: a listing's invite is one of this community, here, with no limit")
	}
	return nil
}

// listedInvite: the invite of community id that link names, if it's on this
// instance and lasts (no expiration, no use limit). g.mu held.
func (g *Groups) listedInvite(id, link string) *invite {
	host := strings.TrimPrefix(strings.TrimPrefix(g.relayURL, "wss://"), "ws://")
	rest, ok := strings.CutPrefix(link, host+"'"+id+"/")
	if !ok {
		return nil
	}
	code, _, _ := strings.Cut(rest, "#")
	inv := g.invites[id][code]
	if inv == nil || inv.Expires != 0 || inv.MaxUses != 0 {
		return nil
	}
	return inv
}

type listed struct {
	ID      string `json:"id"`
	Name    string `json:"name"`
	About   string `json:"about"`
	Members int    `json:"members"`
	Invite  string `json:"invite"`
}

// Register serves the directory: listed communities whose invite still works, most members first.
func (g *Groups) Register(mux *http.ServeMux) {
	mux.HandleFunc("GET "+DirectoryPath, func(w http.ResponseWriter, _ *http.Request) {
		out := []listed{}
		g.mu.Lock()
		for id, l := range g.layouts {
			group := g.groups[id]
			if l.Listing == (Listing{}) || group == nil || g.listedInvite(id, l.Listing.Invite) == nil {
				continue
			}
			out = append(out, listed{id, l.Listing.Name, l.Listing.About, len(group.Members), l.Listing.Invite})
		}
		g.mu.Unlock()
		slices.SortFunc(out, func(a, b listed) int { return b.Members - a.Members })
		w.Header().Set("Access-Control-Allow-Origin", "*")
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(out)
	})
}
