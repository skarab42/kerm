# ADR 0005: Centralized Chord Router & Collision-Free Modal Keymaps

**Status:** Accepted (amends [ADR 0001](0001-keymap-architecture-and-boundaries.md))

## Context

Storing mutable `pending: Vec<KeyInput>` buffers inside every `Keymap<A>` table caused split chord state across layered dispatchers (`global`, `nav`, `modal`, app tables), allowing aborted multi-key chords (such as `g` + `<key>` in `vim` preset) to leak into secondary tables or text inputs. In addition, modal dialogs still matched hardcoded `KeyCode` shortcuts and duplicated keycap hints in locale strings.

## Decision

1. **Immutable `Keymap<A>` + Centralized `ChordState`:** `Keymap<A>` is a pure, immutable lookup table. Each application holds a single `ChordState` (embedded in `CommonKeymap`) exposing `DispatchOutcome::{Matched, Pending, Aborted, Unmatched}` and single-pass multi-layer dispatch (`dispatch_layers`) so active tables evaluate `[pending..., input]` atomically and aborted chords always consume the key without fallthrough.
2. **Zero Hardcoded Semantic `KeyCode` Matches:** Every semantic shortcut in `crates/apps/*` routes through collision-free, per-context `Keymap<A>` tables (including dedicated modal tables) rather than ad-hoc `KeyCode` matching.
3. **Dynamic Keycap Hints:** UI footers, modal legends, and localized hints derive displayed shortcuts dynamically from `Keymap::primary_key` / `primary_non_printable_key` instead of hardcoding key labels in `locales/*.toml`.

## Alternatives Rejected

- **Per-table `was_pending` flags:** Rejected because manual boolean guards across dozens of handlers were brittle, leaked across table boundaries, and could not resolve multi-table prefix priority atomically.
- **Global flat keymap table:** Rejected because distinct modals and panes reuse the same keys for different semantic actions without conflict.

## Consequences

- Multi-key chords behave deterministically across all modals, pickers, and panes with zero fallthrough leaks on abort or `Esc`.
- Adding or overriding bindings in custom keymaps automatically updates both dispatch and rendered UI keycap hints.
