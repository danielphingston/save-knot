# SaveKnot UX Contract

## Product context

- **Audience:** Desktop players managing local game-save backups and optional R2 sync.
- **Primary jobs:** Find a game, inspect saved versions, restore a version, and configure local/cloud backup behavior.
- **Locale:** English interface; dates use the browser's time zone and 12 or 24 hour clock.
- **Accessibility target:** Full keyboard navigation, visible focus, 4.5:1 text contrast, reduced-motion support, and spoken announcements of each move and result. Known gap: a screen reader cannot read the canvas itself.
- **Business context:** `README.md` describes the local-first product and `internal/api/server.go` defines the loopback UI/API boundary and lifecycle endpoints.

## Canonical UI map

| Capability | Canonical owner | Source of truth | Verification |
|---|---|---|---|
| Places and addresses | `ui/app/src/tree.rs` | `Node`, `parse_route`, `route` | Rust tests |
| Zoom, pan, trips | `ui/app/src/camera.rs` | Path plus fraction | Rust tests |
| Card and page content | `ui/app/src/describe.rs` | `Card` and `Row` | Rust tests |
| Changes | `ui/app/src/command.rs` | `Command::steps` | Rust + server tests |
| Forms and dialogs | `ui/app/src/forms.rs` | API validation | Rust + server tests |
| Data and request timing | `ui/app/src/store.rs` | `Key` and `Store::want` | Rust tests |
| Accent and arrangement | `ui/app/src/theme.rs`, `layout.rs` | Validated local preference | Rust tests |

## Behavior invariants

- Scrolling, pinching, and `+`/`-` zoom continuously through every level. One flick stops at the next level instead of running through several.
- Clicking or pressing Enter opens a card; Escape goes back one level. The browser's Back button and saved addresses keep working, including those from the earlier interface.
- Zooming only reads from the local daemon, and only once the view is still. It never contacts R2 and never changes anything.
- Search and filters fade other cards back instead of removing them, so nothing moves while typing.
- Restore, backup deletion, removing a game or a save location, and disconnecting R2 always ask first and say what will happen. Escape closes the dialog, not the page behind it.
- Something deleted while it is open closes back to its parent.
- Live updates never overwrite a form being edited. The R2 secret is dropped as soon as it is saved.
- Accent and library arrangement are kept in the browser. Blocked storage only means the choice lasts until a reload.
- With reduced motion, every move is immediate.
- Without WebGL or a compiled interface, the page says so and what to do.
