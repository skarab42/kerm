# Architecture Decision Records

## Accepted

- [ADR 0001: Keymap Architecture & Single-Source-of-Truth Boundaries](0001-keymap-architecture-and-boundaries.md) — 3-layer `Keymap` cascade (`preset` → `[common.*]` → `[<app>.*]`) and strict boundary between configurable shortcuts and text-editor/terminal primitives.
- [ADR 0002: Workspace Boundaries & Headless Chat Core](0002-headless-chat-core.md) — `kerm-app` (UI-agnostic shared utilities) + `kerm-chat-core` (headless, locale-agnostic chat domain crate) cleanly separating domain logic from terminal presentation.
- [ADR 0003: Named Custom Keymaps (`keymaps/<name>.toml`)](0003-named-custom-keymaps.md) — Named custom keymap profiles under `keymaps/<name>.toml` with `base` inheritance, pure built-in presets, commented scaffolds, and non-destructive `/keymap update` (amends ADR 0001).
- [ADR 0004: Four-Layer Workspace & Mechanical Boundary Enforcement](0004-four-layer-workspace-and-mechanical-boundaries.md) — Dedicated `crates/ui/*` layer (`core` → `services` / `ui` → `apps`), moving `kerm-tui` to `crates/ui/kerm-tui`, and mechanical boundary + `release-plz.toml` parity enforcement via `xtask/` (amends ADR 0002).
- [ADR 0005: Centralized Chord Router & Collision-Free Modal Keymaps](0005-centralized-chord-router-and-modal-keymaps.md) — Immutable `Keymap<A>` tables + single `ChordState` with `DispatchOutcome::Aborted` and atomic multi-layer dispatch, zero hardcoded semantic `KeyCode` matches in apps, and dynamic keycap hints (amends ADR 0001).

## Superseded

*(None yet.)*
