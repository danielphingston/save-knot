# SaveKnot interface

Games and settings in orbit around a center, written in Rust with [egui](https://github.com/emilk/egui), compiled to WebAssembly, and drawn with WebGL. The zoom follows [Continuous UI](https://github.com/chuanqisun/continuous-ui) by Sun Chuanqi: scrolling never cuts to another page, and things show more of themselves as they grow. [`DESIGN.md`](../DESIGN.md) describes how it should look and move.

```sh
make ui         # compile into internal/api/web/dist
make ui-check   # formatting, clippy, and tests
```

Then restart `go run ./cmd/saveknot`. An isolated copy for development: `go run ./cmd/saveknot -data-dir ./.cache/dev -listen 127.0.0.1:32147`.

## How it works

Everything is a node in one tree: SaveKnot, a place such as Storage, a game, a backup, a folder, a file. What a node contains orbits it.

`orbit::pack` puts any number of bodies on rings inside a given space. The camera is a path through the tree plus a fraction. At fraction 0 the last node of the path fills the view, with its bodies around it. As the fraction grows, one body grows until it fills the view itself; at that moment it becomes the new end of the path and the fraction starts over. Both descriptions of that moment draw the same picture, so there is no page change.

The fraction counts octaves of size, so each turn of the wheel enlarges by the same factor whether the target is a large icon or a speck on the rim.

## Where things are

| Module | Job |
|---|---|
| `tree` | The places a person can zoom into, and their addresses |
| `orbit` | Rings and sizes for any number of bodies |
| `systems` | What orbits what, turning, and gliding to new places |
| `camera` | Zoom, pan, trips between places |
| `universe` | Draws orbits, bodies, and their labels |
| `page` | What is written inside a body |
| `bars` | Path, search, status, dialogs, messages |
| `library` | Search, order, health, and folders inside backups |
| `describe` | The words, faces, and buttons of every body and page |
| `store` | A copy of the daemon's data, and when to ask for more |
| `command` | Every change a person can make, as API calls |
| `forms` | Settings and dialogs |
| `paint`, `icon`, `theme` | Drawing helpers, line icons, colors, type |
| `app` | One frame: input, camera, data |
| `platform`, `browser` | What the interface needs from the browser, and the browser's side of it |

Only `browser` needs WebAssembly. Everything else builds natively, and `app_tests` drives the whole interface with a recorded browser and a pretend daemon. `cargo test --release frame_time -- --ignored --nocapture` prints how long a frame takes with 30 to 10,000 games.

## Rules for requests

- Views state what they show with `Store::want` on every frame. Never send a request from drawing code.
- Nothing is requested while the view moves, except for a place the person chose to go to.
- At most five requests run at once, four of them for pictures, and only pictures large enough to see are loaded.
- A copy is reused until a live event names what changed. Bursts of events lead to one refresh.
- Only `Command` changes anything, and only from a button or a confirmed dialog. Zooming must never reach R2.

## Licenses

Space Grotesk and IBM Plex Mono are under the SIL Open Font License; see `app/assets/fonts/`.
