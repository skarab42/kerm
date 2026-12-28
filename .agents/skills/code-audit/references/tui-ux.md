# TUI UX and accessibility

Follow a person's task from startup through completion or recovery in the terminal. Name the intended pane/control and the state and actions the user must perceive. Include switching channels or resizing during an outstanding async operation where that can change the target.

- Trace keyboard entry, activation, exit, focus cycling (`Composer` / `Sidebar` / `Messages` / overlays), and focus restoration when an overlay closes. Verify that every interactive action is reachable by keyboard and matches the bottom help bar (`[Key] Action`). Check Windows/macOS/Linux terminal quirks (e.g. `KeyEventKind::Press`, bracketed paste, `Shift+Enter` vs `Alt+Enter`).
- Inspect onboarding, loading, empty, disconnected, and error states. Verify that progress, connection status, and actionable recovery steps are perceivable without reading logs, and that errors never dump raw technical stacktraces or truncate critical guidance on narrow terminals (e.g. 80×24).
- Check visual contrast and semantic token usage across all 14 built-in dark/light paired themes (`kerm`, `kerm-light`, `laurent`, `laurent-light`, `mono`, `mono-light`, `alpine`, `alpine-light`, `catppuccin-mocha`, `catppuccin-latte`, `tokyo-night`, `tokyo-day`, `rose-pine`, `rose-pine-dawn`), ensuring zero hardcoded widget colors and clean behavior on adaptive terminal backgrounds. Verify that all user-facing copy uses `rust_i18n::t!` with full `en`/`fr` parity and no raw translation keys leaked.
- Verify terminal lifecycle hygiene: alternate screen, raw mode, and bracketed paste are always restored on normal exit, error, and panic, and `tracing` never writes to `stdout`/`stderr` while the TUI is active.

Identify the evidence level for each claim. Source inspection establishes missing handlers or hardcoded strings/colors; `ratatui::backend::TestBackend` tests establish rendered layout, clipping, and focus indicators; live terminal sessions establish platform-specific key/paste/color rendering.
