package api

import (
	"bytes"
	"compress/gzip"
	"context"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"testing/fstest"
)

func fetchUI(handler http.Handler, target string) *httptest.ResponseRecorder {
	response := httptest.NewRecorder()
	handler.ServeHTTP(response, httptest.NewRequestWithContext(context.Background(), http.MethodGet, target, nil))
	return response
}

func TestUIHandlerServesTheCompiledInterface(t *testing.T) {
	t.Parallel()
	var wasm bytes.Buffer
	compressor := gzip.NewWriter(&wasm)
	if _, err := compressor.Write([]byte("\x00asm")); err != nil {
		t.Fatal(err)
	}
	if err := compressor.Close(); err != nil {
		t.Fatal(err)
	}
	files := fstest.MapFS{
		"web/index.html":                  {Data: []byte("app page")},
		"web/unbuilt.html":                {Data: []byte("not built")},
		"web/fallback.css":                {Data: []byte("css")},
		"web/boot.js":                     {Data: []byte("boot")},
		"web/dist/saveknot_ui.js":         {Data: []byte("glue")},
		"web/dist/saveknot_ui_bg.wasm.gz": {Data: wasm.Bytes()},
	}
	handler := uiHandler(files)
	for target, want := range map[string]string{
		"/": "app page", "/settings/r2": "app page", "/boot.js": "boot", "/fallback.css": "css", "/saveknot_ui.js": "glue",
	} {
		if response := fetchUI(handler, target); response.Code != http.StatusOK || response.Body.String() != want {
			t.Errorf("%s: %d %q", target, response.Code, response.Body.String())
		}
	}
	response := fetchUI(handler, "/saveknot_ui_bg.wasm")
	if response.Header().Get("Content-Type") != "application/wasm" || response.Header().Get("Content-Encoding") != "gzip" {
		t.Fatalf("unexpected WebAssembly headers: %v", response.Header())
	}
	reader, err := gzip.NewReader(response.Body)
	if err != nil {
		t.Fatal(err)
	}
	if module, err := io.ReadAll(reader); err != nil || string(module) != "\x00asm" {
		t.Fatalf("unexpected module: %q %v", module, err)
	}
	if response := fetchUI(handler, "/api/unknown"); response.Code != http.StatusNotFound {
		t.Fatalf("unknown API route returned %d", response.Code)
	}

	delete(files, uiScript)
	if response := fetchUI(uiHandler(files), "/"); response.Body.String() != "not built" {
		t.Fatalf("a build without the interface did not explain itself: %q", response.Body.String())
	}
}

func TestPageShellIsEmbeddedAndAllowedByThePolicy(t *testing.T) {
	t.Parallel()
	for _, name := range []string{"index.html", "unbuilt.html", "fallback.css", "boot.js"} {
		data, err := webFiles.ReadFile("web/" + name)
		if err != nil || len(data) == 0 {
			t.Fatalf("missing page file %s: %v", name, err)
		}
		// The policy blocks inline scripts and styles, so none may be needed.
		if page := string(data); strings.Contains(page, "<style") || strings.Contains(page, "style=") || strings.Contains(page, "<script>") {
			t.Fatalf("%s relies on inline code", name)
		}
	}
	if !strings.Contains(contentSecurityPolicy, "'wasm-unsafe-eval'") || strings.Contains(contentSecurityPolicy, "'unsafe-inline'") || strings.Contains(contentSecurityPolicy, "https:") {
		t.Fatalf("unexpected policy: %s", contentSecurityPolicy)
	}
}
