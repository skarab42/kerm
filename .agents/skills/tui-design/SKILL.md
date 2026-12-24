---
name: tui-design
description: Design, review, and refine modern terminal user interfaces (TUIs) for kerm using Rust, Ratatui, and Crossterm. Use when designing new screens, modals, or interactions (threads, autocomplete, message actions, status pickers), reviewing TUI ergonomics and visual hierarchy, or troubleshooting Unicode width, colors, focus, mouse, or cross-terminal rendering.
---

# TUI Design Skill (`kerm` — Ratatui)

Act as a senior terminal product designer and Rust/Ratatui engineer. Every screen, modal, and micro-interaction in `kerm` should feel intentional, breathable, keyboard-first, and cross-terminal — never a cluttered debug console.

Adapted from curated references in `pageton/tui-design-skill`, stripped of non-Rust/non-Ratatui noise and aligned with `kerm`'s engineering guardrails (`AGENTS.md`).

---

## `kerm` Context & Non-Negotiable Invariants

- **Stack:** Rust Edition 2024, `ratatui` 0.30, `crossterm` 0.29, `ratatui-textarea`, `tui-markdown`, `emojis`, TEA architecture (`state` → `ui` → `action` → `runtime`).
- **Shared primitives:** Reuse existing `kerm-tui` building blocks (`ModalFrame`, `render_app_shell`, `render_banner_toast`, `build_responsive_help_bar`, `render_open_composer`, `render_input_box`, `handle_list_picker_key`, `truncate_to_width`, `keymap`) before building new widgets.
- **Aesthetic direction:** Open, breathable terminal layouts (loosely inspired by Charm), subtle single dividers, generous whitespace, rounded centered modals (`Clear` + `BorderType::Rounded`) for focused tasks, semantic `Theme` tokens (zero hardcoded colors), and adaptive dark/light terminal support (`Color::Reset` base).
- **i18n & Hygiene:** Every user-facing string must use `rust_i18n::t!(...)` (synced across `en.toml` and `fr.toml`). Every untrusted remote string must pass through `sanitize_terminal_text` / `sanitize_multiline_text`.
- **Cross-platform:** Must work cleanly on Windows Terminal / ConPTY, macOS (Terminal.app, iTerm2, Ghostty, WezTerm, Kitty), and Linux (X11/Wayland, SSH, `tmux`), down to 80×24 terminals.
- **Verification:** Render changes must be covered by deterministic `TestBackend` tests (including 80×24 checks) and pass all 6 workspace gates in `AGENTS.md`.

---

## Core Design Principles

1. **Visual Hierarchy (4 levels):** Primary content (messages / active modal) → Secondary metadata (timestamps, badges, topics) → Tertiary hints (status strip, keycap help bar) → Ambient structure (dividers). Never flatten everything to one visual weight.
2. **Start Monochrome, Earn Every Color:** Reserve `theme.accent` for active focus and primary signals; `theme.accent_secondary` for keycaps/info; `theme.error` / `status_*` for semantic states. Never color large backgrounds on adaptive themes.
3. **Spacing Over Borders:** Prefer alignment, 2-cell left margins, and thin dividers (`─` / `│`) over nested boxes. Use accented heavy rules (`━` / `┃`) to signal pane focus cleanly across all terminals.
4. **Keyboard-First, Mouse-Friendly:** Every workflow must be effortless with keyboard alone (`Tab`/`Shift+Tab`, `↑`/`↓`/`j`/`k`, `Ctrl+K`, `Enter`, `Esc`, `Ctrl+J` fallback newline) and enhanced naturally with mouse clicks/wheel via `LayoutRegions`.
5. **Graceful States & Feedback:** Loading, empty, truncated (`has_limitation`), reconnecting, and error states must be explicit, non-blocking, and dismissible (`Esc`) without layout jumps. Respect `NO_MOTION` / `REDUCED_MOTION` with static indicators.
6. **Unicode, Width & Security Discipline:** Measure display width with `unicode-width` (not `.len()` or `.chars().count()`), handle double-width emojis (`🔒`, `🚀`) safely, truncate cleanly by grapheme cluster with `…`, and sanitize all untrusted remote strings against ANSI/OSC/BiDi injection before rendering.
7. **Shed, Don't Squish:** Under narrow viewports (`80×24` with a side pane, or `< 60` cols), collapse secondary panels rather than squeezing every column into unreadable 1-character stubs.
8. **Terminal Citizenship & Zero-Latency:** Run event-driven (`EventStream` + `needs_redraw`, 0 % CPU idle), wrap frames in Synchronized Output (`CSI ? 2026 h/l`), preserve native selection (`Shift+drag` / mouse toggle), and guarantee strict teardown order on exit, panic, and `$EDITOR` suspend.

---

## Progressive Reference Loading (Read On Demand)

Load only the reference file(s) relevant to the current task — never load all of them at once:

| When working on… | Read |
| --- | --- |
| Layout hierarchy, spacing, density, breathing room | `references/design-principles.md` |
| Palettes, contrast, dark/light safety, emphasis | `references/color-and-emphasis.md` |
| Keyboard flows, focus, shortcuts, discoverability | `references/interaction-guide.md` |
| Modals, command palettes, lists, badges, toasts, inputs | `references/component-catalog.md` |
| Loading, empty, error, offline/reconnecting states | `references/states-and-feedback.md` |
| Graphemes, wide chars, emojis, truncation, wrapping | `references/unicode-and-text.md` |
| Kitty/Ghostty/iTerm2/Windows Terminal/`tmux`/SSH quirks | `references/terminal-compatibility.md` |
| Idiomatic Rust + Ratatui patterns, layouts, `TestBackend` | `references/ratatui-rust.md` |
| Reviewing an existing screen or PR for UX polish | `references/review-checklist.md` |
| Live interactive PTY inspection, PNG screenshots, WCAG contrast audit | `references/live-inspection.md` |

---

## Workflows

### 1. Design / Spike a New View or Interaction
1. Read `docs/services/<svc>/ux.md` and the 1–2 relevant `references/*.md` files.
2. Propose an ASCII mockup at **80×24** and **120×36** showing hierarchy, focus cues, keybindings, and empty/loading/error states.
3. Call out tradeoffs (e.g. inline vs modal, focus transfer, mouse hit-targets) and align with the user **before** writing code.

### 2. UX & Ergonomics Review of Existing `kerm` UI
1. Read `references/review-checklist.md` plus `references/design-principles.md` (and `interaction-guide.md` if reviewing flows).
2. Inspect `crates/ui/kerm-tui/src/theme.rs`, `crates/apps/<app>/src/ui.rs`, `crates/apps/<app>/src/ui/*.rs`, and `crates/apps/<app>/src/action/{input,overlays,mouse}.rs`.
3. Report concrete, prioritized findings (High / Medium / Polish) tied to exact files and lines — focusing on visual hierarchy, alignment, focus clarity, discoverability, Unicode width, and 80×24 ergonomics.
4. Wait for user selection before implementing fixes.

### 3. Rendering / Terminal Compatibility Debugging
1. Read `references/unicode-and-text.md` and/or `references/terminal-compatibility.md`.
2. Reproduce with a deterministic `TestBackend` test at the failing dimensions before fixing.

### 4. Live Visual, Ergonomics & Accessibility Audit (`tui-pilot`)
1. Read `references/live-inspection.md` plus `references/review-checklist.md`.
2. Build `tui-pilot` and the target app once, start a live PTY session, capture **PNG screenshots** (inspected visually via `read_file`) and **JSON snapshots** (including WCAG 2.1 contrast ratios) across `120×36` and `80×24` in both `dark` and `light` backgrounds.
3. Exercise real user journeys (keyboard navigation, modals, mouse click/scroll, live resize) and always `stop` the session before reporting findings.
