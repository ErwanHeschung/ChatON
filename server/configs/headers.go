package configs

import "net/http"

// SecureHeaders: nothing this server answers is a page to run. A file someone
// uploaded (an SVG, an HTML page) never runs a script on the instance's origin,
// nor is guessed into another type; links leave no referrer.
func SecureHeaders(next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		h := w.Header()
		h.Set("X-Content-Type-Options", "nosniff")
		h.Set("Content-Security-Policy", "default-src 'none'; sandbox; frame-ancestors 'none'")
		h.Set("Referrer-Policy", "no-referrer")
		next.ServeHTTP(w, r)
	})
}
