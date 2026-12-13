package admin

import (
	"bytes"
	"crypto/sha256"
	"encoding/base64"
	"encoding/hex"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"fiatjaf.com/nostr"

	"github.com/ErwanHeschung/ChatON/server/internal/rules"
)

func TestParseKeys(t *testing.T) {
	want := nostr.MustPubKeyFromHex("3bf0c63fcb93463407af97a5e5ee64fa883d107ef9e558472c4eb9aaaefa459d")
	got, err := ParseKeys([]string{want.Hex(), "", " npub180cvv07tjdrrgpa0j7j7tmnyl2yr6yr7l8j4s3evf6u64th6gkwsyjh6w6"})
	if err != nil || len(got) != 2 || got[0] != want || got[1] != want {
		t.Fatalf("%v %v", got, err)
	}
	for _, bad := range []string{"nothex", "npub1nope"} {
		if _, err := ParseKeys([]string{bad}); err == nil {
			t.Errorf("%q accepted", bad)
		}
	}
}

func TestAdmin(t *testing.T) {
	path := filepath.Join(t.TempDir(), "rules.yaml")
	_ = os.WriteFile(path, []byte("limits: {events_per_minute: 7}\n"), 0o600)
	envKey := nostr.Generate().Public()
	store, err := rules.Open(path, []string{envKey.Hex()})
	if err != nil {
		t.Fatal(err)
	}
	admin, someone := nostr.Generate(), nostr.Generate()
	mux := http.NewServeMux()
	srv := httptest.NewServer(mux)
	defer srv.Close()
	(&Admin{Admins: []nostr.PubKey{admin.Public()}, Rules: store, Users: func() int { return 3 }, PublicURL: srv.URL}).Register(mux)

	call := func(sk *nostr.SecretKey, method, path string, body any) (int, View) {
		t.Helper()
		var raw []byte
		if body != nil {
			raw, _ = json.Marshal(body)
		}
		req, _ := http.NewRequest(method, srv.URL+path, bytes.NewReader(raw))
		if sk != nil {
			sum := sha256.Sum256(raw)
			ev := nostr.Event{Kind: nostr.KindHTTPAuth, CreatedAt: nostr.Now(), Tags: nostr.Tags{
				{"u", srv.URL + path}, {"method", method}, {"payload", hex.EncodeToString(sum[:])},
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
		var v View
		_ = json.NewDecoder(resp.Body).Decode(&v)
		return resp.StatusCode, v
	}

	if code, _ := call(nil, "GET", Path, nil); code != 401 {
		t.Errorf("unsigned: %d", code)
	}
	if code, _ := call(&someone, "GET", Path, nil); code != 403 {
		t.Errorf("not an admin: %d", code)
	}
	code, v := call(&admin, "GET", Path, nil)
	if code != 200 || v.Users != 3 || v.Mode != "blacklist" || len(v.Keys) != 0 {
		t.Fatalf("view: %d %+v", code, v)
	}

	bad := someone.Public()
	code, v = call(&admin, "PUT", RulesPath, change{Mode: "whitelist", Instances: []string{"Friend.Example"}, Keys: []string{bad.Hex()}})
	if code != 200 || v.Mode != "whitelist" || v.Instances[0] != "friend.example" || len(v.Keys) != 1 {
		t.Fatalf("saved: %d %+v", code, v)
	}
	r := store.Get()
	if !r.Blocked(bad) || !r.Blocked(envKey) || !r.AllowsInstance("friend.example") || r.AllowsInstance("other.example") || r.Limits.EventsPerMinute != 7 {
		t.Errorf("applied: %+v", r)
	}
	written, _ := os.ReadFile(path)
	if !strings.Contains(string(written), "events_per_minute: 7") || strings.Contains(string(written), envKey.Hex()) {
		t.Errorf("file: %s", written)
	}

	if code, _ := call(&admin, "PUT", RulesPath, change{Mode: "greylist"}); code != 400 {
		t.Errorf("bad mode: %d", code)
	}
	if again, _ := os.ReadFile(path); !bytes.Equal(again, written) || !store.Get().Whitelist {
		t.Error("a refused change touched the rules")
	}
}
