# Terminal Compatibility

A TUI runs inside an arbitrary terminal emulator the user chose, possibly
wrapped in tmux/zellij, possibly over SSH. Assume nothing: detect
capability, degrade gracefully, and never require a feature that is not
universal. Load this reference when choosing features (colors, mouse,
hyperlinks, keyboard protocols) or when a TUI misbehaves on a specific
terminal.

---

## 1. The Universal Baseline

Features that work essentially everywhere (xterm-derived, 1980s-2020s):

- 80x24 minimum grid, resize via SIGWINCH (Unix) / window-buffer events (Windows)
- 16 ANSI colors + bold/dim/reverse/underline
- Alternate screen (`\x1b[?1049h`), cursor show/hide/move
- Basic key codes (arrows, Enter, Esc, Tab, Backspace, F1-F12)
- UTF-8 text (with a Unicode font; the *terminal* supports it, the *font* may not)

Everything beyond this list is optional. Design the core experience to work
on the baseline; use the features below as enhancements.

---

## 2. Capability Matrix

Snapshots vary by version — verify before relying on a cell. `✓` broadly
supported, `~` partial/version-dependent, `✗` not supported.

| Feature | Kitty | Ghostty | WezTerm | Alacritty | iTerm2 | Windows Terminal | tmux | zellij |
|---|---|---|---|---|---|---|---|---|
| Truecolor (24-bit) | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ (3.2+) | ✓ |
| 256 colors | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| Kitty keyboard protocol | ✓ | ✓ | ✓ (opt-in) | ✓ (0.13+) | ✗ | ✓ | pass-through | ✓ |
| Mouse (SGR 1006) | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | via `mouse on` | ✓ |
| Focus events (Mode 1004) | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | `focus-events on` | ✓ |
| Bracketed paste (Mode 2004) | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | pass-through | ✓ |
| Synchronized output (Mode 2026) | ✓ | ✓ | ✓ | ✓ | ✓ (3.5+) | ✓ (1.22+) | pass-through | ~ |
| Unicode Core (Mode 2027) | ✓ | ✓ | ~ | ✗ | ~ | ~ | ~ | ~ |
| Light/Dark reporting (Mode 2031) | ✓ | ✓ | ✓ | ✗ | ✓ | ~ | ~ | ~ |
| OSC 8 hyperlinks | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | `allow-passthrough` | ✓ (0.30+) |
| OSC 9;4 progress bar | ✗ | ✓ | ✓ | ✗ | ✓ | ✓ | pass-through | ~ |
| OSC 52 clipboard | ✓ | ✓ | ✓ | ✓ (write default) | ✓ | ~ | `allow-passthrough` | ~ |
| Desktop notifications (OSC 99/777/9) | ✓ (99) | ✓ (777) | ✓ (777) | ✗ | ✓ (9) | ~ | DCS passthrough | ~ |
| Kitty graphics protocol | ✓ | ✓ | ~ | ✗ | ✗ (imgcat instead) | ✗ | pass-through | ~ |
| BiDi / RTL text | ✓ | ✓ | ✓ | ✗ | ✓ | ✓ | emulator decides | emulator decides |
| Emoji (ZWJ, flags) | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | emulator decides | emulator decides |

Notes:

- **tmux/zellij render nothing themselves** — text is re-rendered by the
  emulator behind them. Color, BiDi, and emoji quality depend on that
  emulator; passthrough controls which escape sequences reach it.
- **tmux DCS passthrough**: OSC 8/52/99/777/9 inside tmux require
  `set -g allow-passthrough on` and wrapping the payload in
  `\x1bPtmux;...\x1b\\` (doubling every inner `\x1b`).
- **Alacritty** (0.13+ / 0.15+) supports Kitty keyboard protocol, Mode 2026
  synchronized output, and OSC 52 clipboard writes by default (`terminal.osc52`).
- **Warp & Unix mouse capture**: never enable `?1003h` (any-motion) blindly on
  Unix (`crossterm::EnableMouseCapture` enables `?1003h`, flooding Warp with
  pixel-motion events). Emit `\x1b[?1000h\x1b[?1006h` on Unix and reserve
  `EnableMouseCapture` for Windows ConPTY.

---

## 3. Feature-Specific Fallbacks

For each optional feature, the graceful-degradation chain:

| Feature | Detection hint | Fallback |
|---|---|---|
| Truecolor | `COLORTERM=truecolor`/`24bit`, `TERM` ends `-direct` | 256 → 16 → mono. Respect `NO_COLOR` |
| Mouse | Try SGR mode; if no `MouseEvent`s arrive, app must remain fully keyboard-operable | Keyboard only; status hint "mouse unsupported" |
| Hyperlinks | No reliable probe; emit OSC 8 anyway | Print the URL as plain text (always do this in fallback mode) |
| Clipboard write | Local: try OS clipboard (`arboard`) first, fall back to OSC 52 on failure. Remote (`SSH_TTY`/`SSH_CONNECTION`): route to OSC 52 (with `tmux` DCS passthrough). Never double-write blindly or show `"Copied"` on an unchecked OSC 52 write when `arboard` failed | Show error notice or plain text for manual copy |
| Synchronized output | Wrap frames in `\x1b[?2026h/l` unconditionally | Harmless no-op on terminals without it |
| Unicode Core (2027) | Enable `\x1b[?2027h` at startup, disable on teardown | Falls back to terminal's default width table |
| Light/Dark (2031) | Enable `\x1b[?2031h` + query `\x1b[?996n` → `CSI ? 997 ; 1\|2 n` | Keep configured preset or `--theme` flag |
| Progress bar (OSC 9;4) | Emit `OSC 9;4;<state>;<pct>` during transfers; **always reset `OSC 9;4;0` on exit/suspend** | Harmless no-op on terminals without it |
| Notifications | Prefer `OSC 99` (Kitty, with `i=` dedup) → `OSC 777` (Ghostty/WezTerm/VTE) → `OSC 9` (iTerm2/Warp/SSH) → `NativeOs` (off-thread) / `BEL` | Silent or in-app banner |
| Kitty keyboard | Probe via `\x1b[?u`; or just parse both legacy and kitty forms | Legacy key parsing loses Shift+Enter and some disambiguation |
| BiDi | Cannot probe; render logical text always | If emulator lacks BiDi, Arabic shows LTR — document this |
| Alternate screen | Universal baseline — always safe | n/a |

Rules:

- **Never hard-fail on a missing optional feature.** The only hard
  requirements are: a TTY, UTF-8, and the minimum grid size.
- **Emit, don't ask.** Probing the terminal (DA/DECRQM) is slow and
  unreliable across tmux/SSH. Prefer env heuristics and harmless-by-default
  sequences.
- **Feature-detect at startup once**, store a `Capabilities` struct, and
  pass it to rendering. Don't re-detect per frame.

### Environment variables — what each one proves

| Variable | Meaning / action |
|---|---|
| `TERM` | Terminal type. Contains `256color` ⇒ 256-color tier; starts with `screen`/`tmux` ⇒ inside a multiplexer; `dumb` ⇒ mono |
| `COLORTERM` | `truecolor`/`24bit` ⇒ 24-bit color. Inside tmux trust it only if it survived the hop (tmux ≥ 3.2 forwards it for capable outer terminals) |
| `TERM_PROGRAM` | Identifies the actual emulator when `TERM` is generic or wrapped: `tmux`, `iTerm.app`, `Apple_Terminal`, `vscode`, `ghostty` |
| `TMUX` / `ZELLIJ` | Set ⇒ inside that multiplexer; capabilities belong to the *outer* emulator, gated by its passthrough settings |
| `WT_SESSION` | Windows Terminal |
| `KITTY_WINDOW_ID` / `GHOSTTY_RESOURCES_DIR` | kitty / Ghostty |
| `VTE_VERSION` | VTE-based emulator (GNOME Terminal and friends) |
| `SSH_TTY` | Remote session — the remote terminfo entry may be missing; keep fallbacks |
| `NO_COLOR` | Present **and non-empty** (`no-color.org`): disable all colors (bold/reverse emphasis still fine) |
| `NO_MOTION` / `REDUCED_MOTION` | Present and non-empty (or `[ui] reduced_motion = true` in `config.toml`): replace animated spinners with static `⋯` (`SpinnerFrame::Static`), suppress decorative ticks, freeze animated image previews on frame 0, and use a steady non-blinking cursor |
| `CLICOLOR` / `CLICOLOR_FORCE` | BSD-style color opt-out / opt-in |

### Color tier ladder

Pick the palette tier once at startup and never emit above it. The middle
tier is the one implementations skip and users notice. Consult `TMUX` and
`TERM_PROGRAM` directly — do not infer the multiplexer from `TERM` alone
(users override `TERM`):

```text
0. inside a multiplexer?  TMUX set, or TERM_PROGRAM = tmux (ZELLIJ likewise)
1. **NO_COLOR set and non-empty**                       → mono (bold/reverse emphasis)
2. COLORTERM ∈ {truecolor, 24bit}, or TERM ends -direct → truecolor (24-bit)
   inside tmux: only a forwarded COLORTERM grants truecolor — a bare
   tmux*/screen* TERM never implies 24-bit, and -direct is not passed
   through by older tmux
3. TERM contains "256color"                             → 256 colors
4. anything else                                        → 16 ANSI colors
```

Notes:

- Under tmux, `TERM` is `tmux*`/`screen*`. Truecolor reaches the screen
  only when tmux's `Tc`/`RGB` capability is enabled for the outer terminal
  — automatic on tmux ≥ 3.2 for known-capable emulators, otherwise
  `set -as terminal-overrides ',*:Tc'`. If `COLORTERM` did not survive the
  hop, drop to tier 3.
- `TERM_PROGRAM` values worth branching on: `tmux` (multiplexer), and
  emulator identities (`iTerm.app`, `vscode`, `ghostty`) when `TERM` is
  generic — e.g. to log which emulator the user is actually on or to
  enable emulator-specific extras.
- **Ratatui does not auto-downgrade colors** to the detected profile —
  pick `Color::Rgb` vs `Color::Indexed(n)` yourself from the tier.
- Define the palette once per tier (or map truecolor → 256 cube → 16 ANSI
  names) instead of scattering raw color values through view code.

---

## 4. Keyboard Protocols

Three families exist, and key *identity* differs between them:

1. **Legacy ANSI** — `Esc [ A` = Up, `Esc [ Z` = Shift+Tab, `Esc [ 11~` =
   F1. Ambiguities: `Ctrl+I` = Tab, `Esc` alone is indistinguishable from
   the start of a sequence (needs a timeout), no Shift+Enter.
2. **Kitty keyboard protocol** (`\x1b[>1u` progressive enhancement) —
   disambiguates modifiers (`Shift+Enter`, `Ctrl+I` vs `Tab`), `Esc`, and
   press/repeat/release events. Supported by Kitty, Ghostty, WezTerm (opt-in),
   Alacritty (0.13+), Windows Terminal, foot, contour.
3. **Windows ConPTY / Win32 console** — emits `KeyEventKind::Press`, `Repeat`,
   and `Release`. Always filter with
   `matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat)` (filtering
   `Press` only breaks key auto-repeat on held arrows/Backspace). Normalize
   `AltGr` (`CONTROL | ALT` on `KeyCode::Char(_)`) so European keyboards
   (AZERTY/QWERTZ) can type `@`, `\`, `{`, `}`, `[`, `]`, `|`, `~`.

Consequences for the agent:

- Support the legacy forms first; treat kitty protocol as an enhancement
  (Ratatui: `PushKeyboardEnhancementFlags`).
- **Never bind**: `Ctrl+C` (SIGINT — users expect quit; catch it, don't
  repurpose) and `Ctrl+Z` (SIGTSTP/suspend). `Ctrl+S`/`Ctrl+Q` are
  XOFF/XON flow control — dead keys unless the app disables flow control
  (termios IXON off, which many editors do to support `Ctrl+S` save);
  don't bind them otherwise.
  `Ctrl+D` is the shell-EOF convention but is safe and common inside a raw-mode
  TUI (scroll-down in vim-style apps) — just don't rely on it outside raw mode.
- `Esc`-prefixed bindings must tolerate the escape-sequence timeout:
  after a lone `Esc`, wait ~50-100ms before acting (frameworks do this).

---

## 5. Mouse, Paste, and Payload Protocols

- **Mouse (SGR 1006 vs X10)**:
  - In **SGR 1006** (`CSI < Cb ; Cx ; Cy M|m`), press/motion ends with uppercase
    `M` and release ends with lowercase `m` while `Cb` preserves the button
    index (`0` left, `1` middle, `2` right). (`button == 3` is legacy X10 only.)
  - On Unix, enable `\x1b[?1000h\x1b[?1006h` (avoid `?1003h` any-motion).
  - Always disable mouse, focus (`?1004l`), paste (`?2004l`), Kitty keyboard,
    and `OSC 9;4;0` **before** `LeaveAlternateScreen` and `disable_raw_mode`
    (teardown order bug leaks raw `[<...` sequences into the shell).
  - Under tmux, `set -g mouse on` is required for mouse events to arrive.
- **Bracketed paste** (`\x1b[?2004h`): paste arrives wrapped in
  `\x1b[200~ … \x1b[201~`. Without it, a paste looks like a flood of
  keystrokes — including `q`, `Enter`, and your action keys. Always enable
  it for inputs and treat pasted content as data, never as key events.
- **Resize**: SIGWINCH may fire many times per second during a drag.
  Debounce layout recomputation (~50ms) and re-render fully on the last one.

---

## 6. Defining Your App's Terminal Requirements

Every TUI should state its minimum contract (put this in the README):

```text
Required:  UTF-8 terminal, 80x24 minimum
Enhanced:  truecolor, mouse
Optional:  OSC 8 hyperlinks, synchronized output
Unsupported:  BiDi shaping by the app (rendered by the emulator)
```

And the app must behave when requirements are missing: mono palette,
keyboard-only navigation, plain-text links. See `review-checklist.md`
(Terminal Resilience).
