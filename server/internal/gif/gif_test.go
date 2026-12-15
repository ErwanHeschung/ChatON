package gif

import (
	"bytes"
	"crypto/sha256"
	"encoding/base64"
	"encoding/hex"
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"

	"fiatjaf.com/nostr"
)

type users map[nostr.PubKey]bool

func (u users) IsLocal(pk nostr.PubKey) bool { return u[pk] }

func TestSearchAndImage(t *testing.T) {
	var asked string
	provider := httptest.NewTLSServer(nil)
	defer provider.Close()
	provider.Config.Handler = http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/v2/search", "/v2/featured":
			asked = r.URL.RawQuery
			_, _ = io.WriteString(w, `{"next":"24","results":[
				{"content_description":"cat","media_formats":{
					"tinygif":{"url":"`+provider.URL+`/small.gif","dims":[220,124]},
					"gif":{"url":"`+provider.URL+`/full.gif","dims":[498,280]}}},
				{"content_description":"no small","media_formats":{"gif":{"url":"`+provider.URL+`/x.gif"}}}]}`)
		case "/small.gif":
			w.Header().Set("Content-Type", "image/gif")
			_, _ = io.WriteString(w, "GIF89a")
		case "/page":
			w.Header().Set("Content-Type", "text/html")
			_, _ = io.WriteString(w, "<html>")
		}
	})

	me, stranger := nostr.Generate(), nostr.Generate()
	mux := http.NewServeMux()
	srv := httptest.NewServer(mux)
	defer srv.Close()
	g := New(provider.URL, "secret-key", srv.URL, users{me.Public(): true}, provider.Client())
	g.Register(mux)

	search := func(sk *nostr.SecretKey, q string) (int, Page) {
		t.Helper()
		raw, _ := json.Marshal(map[string]string{"q": q})
		req, _ := http.NewRequest("POST", srv.URL+Path+"/search", bytes.NewReader(raw))
		if sk != nil {
			sum := sha256.Sum256(raw)
			ev := nostr.Event{Kind: nostr.KindHTTPAuth, CreatedAt: nostr.Now(), Tags: nostr.Tags{
				{"u", srv.URL + Path + "/search"}, {"method", "POST"}, {"payload", hex.EncodeToString(sum[:])},
			}}
			_ = ev.Sign(*sk)
			j, _ := json.Marshal(ev)
			req.Header.Set("Authorization", "Nostr "+base64.StdEncoding.EncodeToString(j))
		}
		resp, err := http.DefaultClient.Do(req)
		if err != nil {
			t.Fatal(err)
		}
		defer resp.Body.Close()
		var p Page
		_ = json.NewDecoder(resp.Body).Decode(&p)
		return resp.StatusCode, p
	}

	if code, _ := search(nil, "cat"); code != 401 {
		t.Errorf("unsigned: %d", code)
	}
	if code, _ := search(&stranger, "cat"); code != 403 {
		t.Errorf("not a local user: %d", code)
	}
	code, page := search(&me, "cat")
	if code != 200 || len(page.Results) != 1 || page.Next != "24" {
		t.Fatalf("search: %d %+v", code, page)
	}
	if !strings.Contains(asked, "q=cat") || !strings.Contains(asked, "key=secret-key") {
		t.Errorf("provider asked %q", asked)
	}
	r := page.Results[0]
	if r.Width != 220 || r.Height != 124 || r.Title != "cat" || strings.Contains(r.Preview, "http") {
		t.Errorf("result %+v", r)
	}
	if _, _ = search(&me, ""); strings.Contains(asked, "q=") {
		t.Errorf("empty query should ask for featured: %q", asked)
	}

	get := func(path string) (int, string) {
		resp, err := http.Get(srv.URL + path)
		if err != nil {
			t.Fatal(err)
		}
		defer resp.Body.Close()
		b, _ := io.ReadAll(resp.Body)
		return resp.StatusCode, string(b)
	}
	if code, body := get(Path + "/" + r.Preview); code != 200 || body != "GIF89a" {
		t.Errorf("preview: %d %q", code, body)
	}
	// The full one 404s at the provider: not served.
	if code, _ := get(Path + "/" + r.Full); code != 502 {
		t.Errorf("missing image: %d", code)
	}
	if code, _ := get(Path + "/" + strings.Repeat("0", 32)); code != 404 {
		t.Errorf("unknown token: %d", code)
	}
	// Only images, even from the provider.
	if code, _ := get(Path + "/" + g.token(provider.URL+"/page")); code != 502 {
		t.Errorf("not an image: %d", code)
	}
	if code, body := get(Path); code != 200 || !strings.Contains(body, `"127.0.0.1"`) {
		t.Errorf("provider name: %d %s", code, body)
	}
	if name("https://api.giphy.com") != "GIPHY" || name("https://api.klipy.com/") != "KLIPY" {
		t.Error("provider names")
	}
}
