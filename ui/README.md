# SaveKnot interface

One zoomable canvas, written in Rust with [egui](https://github.com/emilk/egui), compiled to WebAssembly, and drawn with WebGL. Its manner follows [Continuous UI](https://github.com/chuanqisun/continuous-ui) by Sun Chuanqi: scrolling zooms without steps, and things show more of themselves as they grow.

```sh
make ui         # compile into internal/api/web/dist
make ui-check   # formatting, clippy, and tests
```

Then restart `go run ./cmd/saveknot`. An isolated copy for development: `go run ./cmd/saveknot -data-dir ./.cache/dev -listen 127.0.0.1:32147`.

## How the zoom works

Everything is a node in one tree: SaveKnot, a place such as the library, a game, a backup, a folder, a file. The camera is a path through that tree plus a fraction. At fraction 0 a node fills the window and shows its children as cards. As the fraction grows, one card grows until it fills the window itself; at that moment it becomes the new end of the path and the fraction starts over. Both descriptions of that moment draw the same picture, so there is no page change.

Cards decide what to show from their size on screen: a block of color, then a name, a status, facts, a picture, the cards inside, and finally the full page with its buttons.

## Where things are

| Module | Job |
|---|---|
| `tree` | The places a person can zoom into, and their addresses |
| `camera` | Zoom, pan, trips between places |
| `layout`, `field` | Cluster, ring, grid, and list; cards glide between them |
| `lens` | Opens the card under the pointer and moves its neighbors aside |
| `library` | Search, order, groups, and folders inside backups |
| `describe` | The words and buttons on every card and page |
| `store` | A copy of the daemon's data, and when to ask for more |
| `command` | Every change a person can make, as API calls |
| `forms` | Settings and dialogs |
| `paint`, `theme` | Drawing helpers, colors, type |
| `app` | One frame: input, camera, drawing, data |
| `platform`, `browser` | What the interface needs from the browser, and the browser's side of it |

Only `browser` needs WebAssembly. Everything else builds natively, and `app_tests` drives the whole interface with a recorded browser and a pretend daemon.

## Rules for requests

- Views state what they show with `Store::want` on every frame. Never send a request from drawing code.
- Nothing is requested while the view moves, except for a place the person chose to go to.
- At most three requests run at once, two of them for covers.
- A copy is reused until a live event names what changed. Bursts of events lead to one refresh.
- Only `Command` changes anything, and only from a button or a confirmed dialog. Zooming must never reach R2.

## Licenses

Space Grotesk and IBM Plex Mono are under the SIL Open Font License; see `app/assets/fonts/`.
