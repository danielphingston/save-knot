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
| Orbits and sizes | `ui/app/src/orbit.rs`, `systems.rs` | `pack` | Rust tests |
| Zoom, pan, trips | `ui/app/src/camera.rs` | Path plus fraction | Rust tests |
| Words and buttons | `ui/app/src/describe.rs` | `Card`, `Face`, and `Row` | Rust tests |
| Changes | `ui/app/src/command.rs` | `Command::steps` | Rust + server tests |
| Forms and dialogs | `ui/app/src/forms.rs` | API validation | Rust + server tests |
| Data and request timing | `ui/app/src/store.rs` | `Key` and `Store::want` | Rust tests |
| Accent and motion | `ui/app/src/theme.rs`, `app.rs` | Validated local preference | Rust tests |

## Behavior invariants

- Scrolling, pinching, and `+`/`-` zoom continuously through every level. One flick stops at the next level instead of running through several. A view may rest at any size in between.
- Clicking or pressing Enter flies to a body; Escape goes back one level. A body holds still while the pointer is over it, and even the smallest can be clicked. The browser's Back button and saved addresses keep working, including those from the earlier interface.
- Zooming only reads from the local daemon, and only once the view is still. It never contacts R2 and never changes anything.
- With "Closest: recently played", a game's orbit follows its latest sign of life: when Steam last ran it, or when its saves last changed. The time of a backup never counts, because old games are backed up too. A game that becomes active glides inward within seconds, without a reload.
- Every game stays on screen at any library size. Search and filters bring matches to the center and keep the rest on the rim.
- Restore, backup deletion, removing a game or a save location, and disconnecting R2 always ask first and say what will happen. Escape closes the dialog, not the page behind it.
- Something deleted while it is open closes back to its parent.
- Live updates never overwrite a form being edited. The R2 secret is dropped as soon as it is saved.
- Orbits stop when asked to, when nobody has touched anything for 90 seconds, and while the tab is hidden.
- Colors and motion are kept in the browser. Blocked storage only means the choice lasts until a reload.
- With reduced motion, orbits stand still and every move is immediate.
- Without WebGL or a compiled interface, the page says so and what to do.
