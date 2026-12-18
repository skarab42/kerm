# ADR 0001: Keymap Architecture & Single-Source-of-Truth Boundaries

**Status:** Accepted

## Context

`kerm` ships multiple TUI apps (`kerm-chat`, `kerm-meet`, and future services) plus shared modals and pickers in `kerm-tui`. Hardcoded `KeyCode` matches scattered across reducers caused drift between presets (`default`, `vim`, `vscode`), custom keymap overrides, and rendered help bars.

## Decision

1. **3-Layer Action→Keys Cascade (`keybinds`):** All configurable shortcuts resolve via `base` preset → `[common.*]` (`global`, `nav`, `composer`, `modal`) → `[<app>.*]` (`chat.*`, `meet.*`) in named custom keymaps under `<config_dir>/kerm/keymaps/<name>.toml` (loaded by `KeymapRegistry` alongside pure built-in presets), with automatic prefix/extension conflict eviction, `[]` unbinding, multi-key chord tracking, and reverse lookup for dynamic help bars.
2. **Strict Single-Source-of-Truth Boundary:**
   - **Must dispatch through `Keymap`:** Every semantic application, pane, navigation, and modal shortcut (including `redraw`, modal toggles/confirmations, picker cycling, and app-specific modal/lobby actions).
   - **Intentionally outside custom keymap files:** Only low-level terminal normalization (`AltGr` stripping in `kerm-tui::terminal::events`) and inline text-editor primitives (`ratatui-textarea` cursor/word/undo editing, `apply_line_key`, single-line newline guards, `Right` ghost-text acceptance, and bare-printable typing guards in filterable inputs).

## Alternatives Rejected

- **Per-app flat key tables without `[common.*]` inheritance:** Rejected because users would have to duplicate navigation and modal overrides in every app section.
- **Routing every keystroke (including text editing) through custom keymaps:** Rejected because `ratatui-textarea` already provides cross-platform text-editing ergonomics; duplicating them would violate KISS and Reuse Over Reinvention.

## Consequences

- Every new semantic shortcut in any `kerm` TUI must be added to a `Keymap` action enum rather than matched directly on `KeyCode`, keeping presets, custom `keymaps/<name>.toml` files, and dynamic help bars permanently in sync.
- New TUI apps automatically inherit `[common.*]` bindings and shared picker/modal dispatchers from `kerm-tui`.
