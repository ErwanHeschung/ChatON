// Package admin: the instance's administration from a client, for the keys of
// SERVER_ADMINS, signed in NIP-98 (spec/federation.md § 6, Administrer depuis l'app).
package admin

import (
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"slices"
	"strings"
	"time"

	"fiatjaf.com/nostr"
	"fiatjaf.com/nostr/nip19"

	"github.com/ErwanHeschung/ChatON/server/internal/handlers"
	"github.com/ErwanHeschung/ChatON/server/internal/models/dto"
	"github.com/ErwanHeschung/ChatON/server/internal/nip98"
	"github.com/ErwanHeschung/ChatON/server/internal/rules"
)

const (
	Path      = "/api/admin"
	RulesPath = "/api/admin/rules"
)

type Admin struct {
	Admins    []nostr.PubKey
	Rules     *rules.Store
	Users     func() int
	Voice     bool
	PublicURL string
}

// View: what GET returns, and PUT after saving.
type View struct {
	Users     int      `json:"users"`
	Voice     bool     `json:"voice"`
	Mode      string   `json:"mode"`
	Instances []string `json:"instances"`
	Keys      []string `json:"keys"`
}

type change struct {
	Mode      string   `json:"mode"`
	Instances []string `json:"instances"`
	Keys      []string `json:"keys"`
}

// ParseKeys reads SERVER_ADMINS: hex keys or npubs.
func ParseKeys(list []string) ([]nostr.PubKey, error) {
	var out []nostr.PubKey
	for _, s := range list {
		s = strings.TrimSpace(s)
		if s == "" {
			continue
		}
		if strings.HasPrefix(s, "npub1") {
			if _, v, err := nip19.Decode(s); err == nil {
				if pk, ok := v.(nostr.PubKey); ok {
					out = append(out, pk)
					continue
				}
			}
			return nil, fmt.Errorf("bad npub %q", s)
		}
		pk, err := nostr.PubKeyFromHex(s)
		if err != nil {
			return nil, fmt.Errorf("key %q: %w", s, err)
		}
		out = append(out, pk)
	}
	return out, nil
}

func (a *Admin) Register(mux *http.ServeMux) {
	mux.HandleFunc("GET "+Path, func(w http.ResponseWriter, r *http.Request) {
		if a.allowed(w, r, nil) {
			a.view(w)
		}
	})
	mux.HandleFunc("PUT "+RulesPath, func(w http.ResponseWriter, r *http.Request) {
		body, err := io.ReadAll(io.LimitReader(r.Body, 1<<20))
		if err != nil {
			handlers.HandleError(w, dto.ErrInvalidInput("Unreadable body", err))
			return
		}
		if !a.allowed(w, r, body) {
			return
		}
		var c change
		if err := json.Unmarshal(body, &c); err != nil {
			handlers.HandleError(w, dto.ErrInvalidInput("Expected {mode, instances, keys}", err))
			return
		}
		if err := a.Rules.Save(c.Mode, c.Instances, c.Keys); err != nil {
			handlers.HandleError(w, dto.ErrInvalidInput("Rules not saved", err))
			return
		}
		a.view(w)
	})
}

// allowed: signed by an admin key, else answered with 401 or 403.
func (a *Admin) allowed(w http.ResponseWriter, r *http.Request, body []byte) bool {
	pk, err := nip98.Verify(r, a.PublicURL+r.URL.Path, body, time.Now())
	if err != nil {
		handlers.HandleError(w, dto.ErrUnauthorized("Invalid NIP-98 authorization", err))
		return false
	}
	if !slices.Contains(a.Admins, pk) {
		handlers.HandleError(w, dto.ErrForbidden("Not an admin of this instance", nil))
		return false
	}
	return true
}

func (a *Admin) view(w http.ResponseWriter) {
	r := a.Rules.Get()
	v := View{Users: a.Users(), Voice: a.Voice, Mode: r.Mode(), Instances: append([]string{}, r.Instances...), Keys: []string{}}
	for _, pk := range a.Rules.FileKeys() {
		v.Keys = append(v.Keys, pk.Hex())
	}
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(v)
}
