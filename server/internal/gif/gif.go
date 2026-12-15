// Package gif relays a GIF provider's search (spec/federation.md § 3, GIF):
// the provider sees the instance, never the user. Results come back as
// random tokens, so the instance only ever fetches what the provider gave it.
package gif

import (
	"crypto/rand"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"strings"
	"sync"
	"time"

	"fiatjaf.com/nostr"

	"github.com/ErwanHeschung/ChatON/server/internal/handlers"
	"github.com/ErwanHeschung/ChatON/server/internal/models/dto"
	"github.com/ErwanHeschung/ChatON/server/internal/nip98"
)

const (
	Path     = "/api/gif"
	limit    = 24
	maxImage = 8 << 20
	tokenTTL = time.Hour
	// ponytail: tokens in memory, cleared when full; a restart forgets them (an
	// open picker searches again).
	maxTokens = 20_000
)

type Directory interface {
	IsLocal(pubkey nostr.PubKey) bool
}

type GIF struct {
	base      string // the provider, Tenor v2 API
	key       string
	provider  string
	publicURL string
	dir       Directory
	client    *http.Client // provider and images: public addresses only
	now       func() time.Time

	mu     sync.Mutex
	tokens map[string]token
}

type token struct {
	url     string
	expires time.Time
}

// New: base is the provider's API root (https://api.giphy.com when empty).
func New(base, key, publicURL string, dir Directory, client *http.Client) *GIF {
	if base == "" {
		base = "https://api.giphy.com"
	}
	base = strings.TrimSuffix(base, "/")
	return &GIF{
		base: base, key: key, provider: name(base), publicURL: strings.TrimSuffix(publicURL, "/"),
		dir: dir, client: client, now: time.Now, tokens: map[string]token{},
	}
}

// name: what the picker credits, from the API host.
func name(base string) string {
	u, err := url.Parse(base)
	if err != nil {
		return base
	}
	switch h := u.Hostname(); {
	case strings.HasSuffix(h, "giphy.com"):
		return "GIPHY"
	case strings.HasSuffix(h, "klipy.com"):
		return "KLIPY"
	default:
		return h
	}
}

func (g *GIF) Register(mux *http.ServeMux) {
	mux.HandleFunc("GET "+Path, func(w http.ResponseWriter, _ *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(map[string]string{"provider": g.provider})
	})
	mux.HandleFunc("POST "+Path+"/search", g.search)
	mux.HandleFunc("GET "+Path+"/{token}", g.image)
}

// Result: one GIF, as tokens for its small and full images.
type Result struct {
	Preview string `json:"preview"`
	Full    string `json:"full"`
	Width   int    `json:"width"`
	Height  int    `json:"height"`
	Title   string `json:"title"`
}

type Page struct {
	Results []Result `json:"results"`
	Next    string   `json:"next"`
}

// tenor: the Tenor v2 response, what we read of it.
type tenor struct {
	Results []struct {
		Title        string `json:"title"`
		Description  string `json:"content_description"`
		MediaFormats map[string]struct {
			URL  string `json:"url"`
			Dims []int  `json:"dims"`
		} `json:"media_formats"`
	} `json:"results"`
	Next string `json:"next"`
}

func (g *GIF) search(w http.ResponseWriter, r *http.Request) {
	body, err := io.ReadAll(io.LimitReader(r.Body, 1024))
	if err != nil {
		handlers.HandleError(w, dto.ErrInvalidInput("Unreadable body", err))
		return
	}
	pubkey, err := nip98.Verify(r, g.publicURL+r.URL.Path, body, g.now())
	if err != nil {
		handlers.HandleError(w, dto.ErrUnauthorized("Invalid NIP-98 authorization", err))
		return
	}
	if !g.dir.IsLocal(pubkey) {
		handlers.HandleError(w, dto.ErrForbidden("Only this instance's users", nil))
		return
	}
	var req struct {
		Q   string `json:"q"`
		Pos string `json:"pos"`
	}
	if err := json.Unmarshal(body, &req); err != nil || len(req.Q) > 100 {
		handlers.HandleError(w, dto.ErrInvalidInput("Expected {q, pos}", err))
		return
	}
	page, err := g.query(req.Q, req.Pos)
	if err != nil {
		handlers.HandleError(w, &dto.AppError{Status: http.StatusBadGateway, Message: "GIF provider unavailable", RawErr: err})
		return
	}
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(page)
}

func (g *GIF) query(q, pos string) (Page, error) {
	params := url.Values{
		"key": {g.key}, "client_key": {"chaton"}, "limit": {fmt.Sprint(limit)},
		"media_filter": {"tinygif,gif"}, "contentfilter": {"medium"},
	}
	path := "/v2/featured"
	if q = strings.TrimSpace(q); q != "" {
		path = "/v2/search"
		params.Set("q", q)
	}
	if pos != "" {
		params.Set("pos", pos)
	}
	resp, err := g.client.Get(g.base + path + "?" + params.Encode())
	if err != nil {
		// The URL carries the key: don't let it reach the log.
		var ue *url.Error
		if errors.As(err, &ue) {
			err = ue.Err
		}
		return Page{}, err
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		return Page{}, fmt.Errorf("provider: %s", resp.Status)
	}
	var t tenor
	if err := json.NewDecoder(io.LimitReader(resp.Body, 1<<20)).Decode(&t); err != nil {
		return Page{}, fmt.Errorf("provider: %w", err)
	}
	page := Page{Results: []Result{}, Next: t.Next}
	for _, r := range t.Results {
		small, full := r.MediaFormats["tinygif"], r.MediaFormats["gif"]
		if small.URL == "" || full.URL == "" {
			continue
		}
		title := r.Description // Tenor's; GIPHY fills title instead
		if title == "" {
			title = r.Title
		}
		res := Result{Preview: g.token(small.URL), Full: g.token(full.URL), Title: title}
		if len(small.Dims) == 2 {
			res.Width, res.Height = small.Dims[0], small.Dims[1]
		}
		page.Results = append(page.Results, res)
	}
	return page, nil
}

func (g *GIF) token(u string) string {
	b := make([]byte, 16)
	_, _ = rand.Read(b)
	t := hex.EncodeToString(b)
	now := g.now()
	g.mu.Lock()
	defer g.mu.Unlock()
	if len(g.tokens) >= maxTokens {
		for k, v := range g.tokens {
			if now.After(v.expires) {
				delete(g.tokens, k)
			}
		}
		if len(g.tokens) >= maxTokens {
			g.tokens = map[string]token{}
		}
	}
	g.tokens[t] = token{u, now.Add(tokenTTL)}
	return t
}

func (g *GIF) image(w http.ResponseWriter, r *http.Request) {
	g.mu.Lock()
	t, ok := g.tokens[r.PathValue("token")]
	g.mu.Unlock()
	if !ok || g.now().After(t.expires) || !strings.HasPrefix(t.url, "https://") {
		http.NotFound(w, r)
		return
	}
	resp, err := g.client.Get(t.url)
	if err != nil {
		http.Error(w, "GIF unavailable", http.StatusBadGateway)
		return
	}
	defer resp.Body.Close()
	mime := resp.Header.Get("Content-Type")
	if resp.StatusCode != http.StatusOK || !strings.HasPrefix(mime, "image/") || resp.ContentLength > maxImage {
		http.Error(w, "GIF unavailable", http.StatusBadGateway)
		return
	}
	b, err := io.ReadAll(io.LimitReader(resp.Body, maxImage+1))
	if err != nil || len(b) > maxImage {
		http.Error(w, "GIF unavailable", http.StatusBadGateway)
		return
	}
	w.Header().Set("Content-Type", mime)
	w.Header().Set("Cache-Control", "private, max-age=3600")
	_, _ = w.Write(b)
}
