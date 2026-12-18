# Architecture Decision Records

## Accepted

- [ADR 0001: Keymap Architecture & Single-Source-of-Truth Boundaries](0001-keymap-architecture-and-boundaries.md) — 3-layer `Keymap` cascade (`preset` → `[common.*]` → `[<app>.*]`) and strict boundary between configurable shortcuts and text-editor/terminal primitives.
- [ADR 0002: Workspace Boundaries & Headless Chat Core](0002-headless-chat-core.md) — `kerm-app` (UI-agnostic shared utilities) + `kerm-chat-core` (headless, locale-agnostic chat domain crate) cleanly separating domain logic from terminal presentation.
- [ADR 0003: Named Custom Keymaps (`keymaps/<name>.toml`)](0003-named-custom-keymaps.md) — Named custom keymap profiles under `keymaps/<name>.toml` with `base` inheritance, pure built-in presets, commented scaffolds, and non-destructive `/keymap update` (amends ADR 0001).

## Superseded

*(None yet.)*
