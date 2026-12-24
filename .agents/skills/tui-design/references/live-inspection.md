# Live TUI Visual & Accessibility Inspection (`tui-pilot`)

`tui-pilot` is a workspace-internal Playwright-style PTY driver built into `xtask` behind the optional `tui-pilot` feature. It runs the real `kerm` binary inside a native PTY (`ConPTY` on Windows, Unix PTY on macOS/Linux), emulates the screen with `vt100`, renders crisp **PNG screenshots** (inspectable visually via `read_file`), and computes **WCAG 2.1 contrast ratios** on all visible text cells.

---

## 1. Build Once

Build the target app, the offline mock server (recommended for repeatable UX/theme audits), and `tui-pilot` before starting a session so each command executes in `< 20 ms`:

```powershell
cargo build -p kerm-chat -p kerm-chat-mock -p xtask --features tui-pilot --bin tui-pilot
```

On Windows, the compiled binaries live at `.\target\debug\tui-pilot.exe`, `.\target\debug\kerm-chat.exe`, and `.\target\debug\kerm-chat-mock.exe` (on Unix: `./target/debug/...`).

---

## 2. Offline Mock Mode (Default) vs Live Account Mode

- **Offline deterministic mode (recommended by default):** Run `kerm-chat-mock` (in-memory kChat v4 REST + Pusher v7 WebSocket server seeded with 6 users, 5 channels, 3 DMs, categories, threads, drafts, saved posts, and custom emojis) and pass `--config-dir` to `kerm-chat` so your real config/keyring is never touched:
  ```powershell
  $mockLog = ".\target\tui-pilot\mock.env"
  New-Item -ItemType Directory -Force -Path ".\target\tui-pilot\cfg" | Out-Null
  $mock = Start-Process .\target\debug\kerm-chat-mock.exe -RedirectStandardOutput $mockLog -PassThru -WindowStyle Hidden
  # Wait briefly until mock.env has KERM_CHAT_API_URL / KERM_CHAT_WS_URL / KERM_API_TOKEN
  Start-Sleep -Milliseconds 300
  .\target\debug\tui-pilot.exe start --cols 120 --rows 36 --env-file $mockLog -- .\target\debug\kerm-chat.exe --config-dir .\target\tui-pilot\cfg
  ```
  Remember to stop `$mock` (`Stop-Process -Id $mock.Id`) right after `tui-pilot stop`.
- **Live account mode (when verifying real Infomaniak API / Pusher behavior):** Pass `--env-file .env.agent` to `start` instead of `kerm-chat-mock`. Never read, print, or commit `.env.agent`, and avoid capturing private tokens on screen.

---

## 3. Session Lifecycle & Commands

All commands accept `--session <name>` (default: `default`) so multiple TUIs can run concurrently.

| Command | Purpose |
| --- | --- |
| `start --cols 120 --rows 36 [--env-file .env.agent] [--cwd <dir>] -- <cmd...>` | Start a background PTY session (`TERM=xterm-256color`, `COLORTERM=truecolor`). Never logs `.env` values. |
| `wait [--text <needle>] [--stable-ms 150] [--timeout-ms 10000]` | Wait until text appears and/or the screen stops mutating. |
| `press <key>...` | Send named keys: `Enter`, `Tab`, `Shift+Tab`, `Esc`, `Space`, `Backspace`, `Delete`, `Up`/`Down`/`Left`/`Right`, `Home`/`End`, `PageUp`/`PageDown`, `F1`–`F12`, `Ctrl+<ch>`, `Alt+<ch>`, single chars. |
| `type "<text>"` | Send literal UTF-8 text. |
| `click <col> <row> [--button left\|middle\|right]` | Send an SGR mouse press+release at 0-indexed `(col, row)`. |
| `scroll <up\|down> <col> <row> [--steps 3]` | Send SGR mouse wheel events at 0-indexed `(col, row)`. |
| `resize <cols> <rows>` | Resize the live PTY and terminal emulator (e.g. `80 24` ↔ `120 36`). |
| `snapshot [--json] [--bg dark\|light]` | Print plain-text screen buffer, or structured JSON with dimensions, cursor, and WCAG contrast report. |
| `screenshot --out <path.png> [--bg dark\|light]` | Render the current screen to a PNG image (with geometric box-drawing + monospace font) and print its path. |
| `stop` | Terminate the child process and shut down the daemon cleanly. |

## 4. Standard Senior UX / Accessibility Audit Loop

Follow the **Observe → Inspect → Act → Verify → Stop** loop:

1. **Boot & Stabilize (`120×36`):**
   Launch `kerm-chat` via `tui-pilot start` (using `kerm-chat-mock` + isolated `--config-dir` as shown in §2, or `--env-file .env.agent` for live checks), then wait for the initial frame:
   ```powershell
   .\target\debug\tui-pilot.exe wait --stable-ms 400 --timeout-ms 15000
   ```
2. **Capture Visual + Contrast Baseline (Dark & Light):**
   ```powershell
   .\target\debug\tui-pilot.exe screenshot --out .\target\tui-pilot\120x36-dark.png --bg dark
   .\target\debug\tui-pilot.exe screenshot --out .\target\tui-pilot\120x36-light.png --bg light
   .\target\debug\tui-pilot.exe snapshot --json --bg dark
   .\target\debug\tui-pilot.exe snapshot --json --bg light
   ```
   Open both PNGs with `read_file` to visually evaluate hierarchy, whitespace, border alignment, truncation, and dark/light legibility.
3. **Exercise Key Flows:**
   - Focus switching (`Tab`, `Shift+Tab`), help modal (`?` / `F1`), command palette / quick switcher (`Ctrl+k`), channel navigation (`Down`, `Enter`), thread panel, composer input (`type`), dismiss (`Esc`).
   - Mouse hit-targets (`click <col> <row>`, `scroll down <col> <row> --steps 3`).
   - Wait (`wait --stable-ms 150`) and take a PNG screenshot at each key state.
4. **Stress-Test Compact Terminal (`80×24`):**
   ```powershell
   .\target\debug\tui-pilot.exe resize 80 24
   .\target\debug\tui-pilot.exe wait --stable-ms 200
   .\target\debug\tui-pilot.exe screenshot --out .\target\tui-pilot\80x24-dark.png --bg dark
   ```
   Inspect the `80×24` PNG via `read_file` for clipped badges, broken wrapping, overlapping modals, or unreadable help bars.
5. **Optional `NO_COLOR` Monochrome Check:**
   Verify hierarchy without color by starting a short session with `NO_COLOR=1` and inspecting the resulting PNG (`BOLD`, `REVERSED`, heavy rules `━`/`┃`, and symbols must remain unambiguous).
6. **Always Clean Up:**
   ```powershell
   .\target\debug\tui-pilot.exe stop
   ```

---

## 5. Accessibility & UX Evaluation Rubric

When reviewing `screenshot` PNGs and `snapshot --json` contrast reports, flag:
- **WCAG Contrast:** Any primary or secondary text pair below **4.5:1** (AA) on `dark` or `light` backgrounds (note: ambient dividers are excluded automatically; dim/tertiary hints should stay legible and never fall below ~3.0:1).
- **Color-Only Signifiers:** Unread counts, focus states, errors, or active panes that disappear without color (must pair with weight, heavy dividers `━`/`┃`, icons, or badges).
- **Focus Clarity & Discoverability:** At any moment, can a first-time user tell in < 1 second which pane/control owns keyboard focus and what `Esc` / `Enter` / `Tab` will do?
- **80×24 Ergonomics:** Zero border misalignment, zero clipped modal titles or keycap hints, graceful ellipsis (`…`) truncation.
- **Interaction Efficiency:** Count keystrokes for core tasks and flag dead ends or unexpected focus jumps.
