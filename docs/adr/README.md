# Architecture Decision Records

## Accepted

- [ADR 0001: Keymap Architecture & Single-Source-of-Truth Boundaries](0001-keymap-architecture-and-boundaries.md) — 3-layer `Keymap` cascade (`preset` → `[common.*]` → `[<app>.*]`) and strict boundary between configurable shortcuts and text-editor/terminal primitives.
- [ADR 0002: Workspace Boundaries & Headless Chat Core](0002-headless-chat-core.md) — `kerm-app` (UI-agnostic shared utilities) + `kerm-chat-core` (headless, locale-agnostic chat domain crate) cleanly separating domain logic from terminal presentation.

## Superseded

*(None yet.)*
