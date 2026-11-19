package configs

import (
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
)

func TestSecureHeaders(t *testing.T) {
	svg := http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		w.Header().Set("Content-Type", "image/svg+xml")
		_, _ = w.Write([]byte(`<svg><script>alert(1)</script></svg>`))
	})
	rec := httptest.NewRecorder()
	SecureHeaders(svg).ServeHTTP(rec, httptest.NewRequest(http.MethodGet, "/abc.svg", nil))
	h := rec.Header()
	if !strings.Contains(h.Get("Content-Security-Policy"), "sandbox") || h.Get("X-Content-Type-Options") != "nosniff" {
		t.Fatalf("an uploaded file may run as a page: %v", h)
	}
}
