package api

import (
	"embed"
	"io/fs"
	"net/http"
	"strings"
)

// webFiles holds the page shell and the compiled Rust UI. web/dist is written
// by `make ui` and is not checked in, so a plain `go build` still works and
// serves a page that explains the missing step.
//
//go:embed web/index.html web/unbuilt.html web/fallback.css web/boot.js web/dist
var webFiles embed.FS

const (
	uiScript = "web/dist/saveknot_ui.js"
	uiWasm   = "saveknot_ui_bg.wasm"

	// WebAssembly needs 'wasm-unsafe-eval'; it does not allow JavaScript eval.
	// Pictures come from this server or from data and blob URLs it decodes.
	contentSecurityPolicy = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; img-src 'self' data: blob:; connect-src 'self'; font-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
)

func uiHandler(files fs.FS) http.Handler {
	page := "web/index.html"
	if _, err := fs.Stat(files, uiScript); err != nil {
		page = "web/unbuilt.html"
	}
	return http.HandlerFunc(func(writer http.ResponseWriter, request *http.Request) {
		path := strings.TrimPrefix(request.URL.Path, "/")
		if strings.HasPrefix(path, "api/") {
			http.NotFound(writer, request)
			return
		}
		// Assets are replaced with the executable, so browsers must recheck.
		writer.Header().Set("Cache-Control", "no-cache")
		switch path {
		case "fallback.css":
			http.ServeFileFS(writer, request, files, "web/fallback.css")
		case "boot.js":
			http.ServeFileFS(writer, request, files, "web/boot.js")
		case "saveknot_ui.js":
			http.ServeFileFS(writer, request, files, uiScript)
		case uiWasm:
			writer.Header().Set("Content-Type", "application/wasm")
			writer.Header().Set("Content-Encoding", "gzip")
			http.ServeFileFS(writer, request, files, "web/dist/"+uiWasm+".gz")
		default:
			http.ServeFileFS(writer, request, files, page)
		}
	})
}
