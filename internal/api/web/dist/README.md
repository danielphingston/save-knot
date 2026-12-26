The compiled interface goes here. `make ui` writes it from the Rust code in
`ui/`, and Git ignores it. This file keeps the folder in the repository so
`go build` always has something to embed.
