# Embedded page

The interface itself is Rust code in [`ui/`](../../../ui/README.md). This folder holds the page around it, which Go embeds:

- `index.html`: the canvas, a live region for announcements, and a notice shown while loading or when the interface cannot run.
- `boot.js`: starts the compiled interface and explains missing WebGL.
- `fallback.css`: styles for everything outside the canvas.
- `unbuilt.html`: shown when Go was built without `make ui`.
- `dist/`: output of `make ui`. Git ignores it. The WebAssembly module is stored compressed and served with `Content-Encoding: gzip`.

`internal/api/ui.go` serves these files and sets the content security policy. The policy allows WebAssembly but no inline scripts, no inline styles, and no requests to other hosts.
