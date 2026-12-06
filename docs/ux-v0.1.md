# kirck v0.1 UX Specification

## 1. Design Direction

**Modern ergonomics + classic IRC feel:**
- Clean, high-signal layout with a persistent channel/DM sidebar, unread counters, and Markdown rendering.
- Classic IRC presentation in the message stream (`[HH:MM] <nick>`), thin status bar, slash commands (`/join`, `/msg`, `/me`, `/quit`), and 100% keyboard-driven navigation.

---

## 2. Screen Layout

```text
+----------------------+--------------------------------------------------------+
| [workspace-name]     | #general — Topic or channel header                     |
|----------------------|--------------------------------------------------------|
| ★ FAVORITES          | ─── 2026-12-06 ─────────────────────────────────────── |
|   #general           | [14:10] <alice> Salut ! On déploie la **v0.1** ?       |
|   #dev         (3)   | [14:11] <bob>   Carrément 🚀                           |
|                      |                 `cargo test --workspace` est au vert.  |
| # CHANNELS           |                 [2 rep]                                |
|   #random            | [14:12] * alice déploie en prod                        |
|   #ops        (@1)   | [14:13] <bob>   [file: report.pdf]                     |
|                      |                                                        |
| @ DIRECT MESSAGES    |                                                        |
|   ● alice            |                                                        |
|   ○ charlie    (1)   |                                                        |
+----------------------+--------------------------------------------------------+
| [WS: ●] workspace/#general | 24 msgs | Ctrl+K: switch | /help                 |
+-------------------------------------------------------------------------------+
| > _                                                                           |
+-------------------------------------------------------------------------------+
```

### Visual Conventions (v0.1)

- **Message rows:** `[HH:MM] <username>` (consistent per-author terminal color) followed by Markdown-rendered body (`tui-markdown`) and resolved Unicode emojis (`emojis`).
- **System posts (`system_*`):** Muted dim row (e.g. `[14:05] -- alice joined #general`).
- **Threads (deferred to M4):** Filter reply posts (`root_id != ""`) from the main stream and show a subtle `[N rep]` tag on root messages with `reply_count > 0`.
- **Attachments & custom emojis (KISS):** Render `[file: <name>]` / `[image: <name>]` and `:custom_emoji:` as styled placeholders.
- **Plan history cap:** When `has_limitation == true` and no older posts remain, display a quiet separator line at the top of the stream (`--- History limited by kSuite plan ---`).

---

## 3. Slash Commands (v0.1)

Typed directly in the bottom composer:

| Command | Behavior |
| --- | --- |
| `/join <channel>` | Switch to a channel by name (fuzzy/prefix match within current workspace). |
| `/msg <user> [text]` | Open DM with `<user>` (and optionally send `[text]` immediately). |
| `/me <action>` | Send an IRC-style action message (`_<action>_`). |
| `/ws [name]` | List workspaces or switch to workspace `<name>`. |
| `/clear` | Clear local scrollback view (does not delete server messages). |
| `/help` | Show keybindings and available commands in a lightweight overlay or status notice. |
| `/quit` / `/q` | Cleanly disconnect Pusher, restore terminal, and exit. |

---

## 4. Keybindings (v0.1)

| Context | Key | Action |
| --- | --- | --- |
| Global | `Ctrl+C` | Quit cleanly |
| Global | `Tab` / `Shift+Tab` | Cycle focus (Composer ↔ Sidebar ↔ Messages) |
| Global | `Alt+Up` / `Alt+Down` | Previous / next channel (IRC-style fast switch) |
| Global | `Ctrl+K` | Quick channel/DM switcher filter |
| Sidebar | `Up`/`Down` or `j`/`k` | Move selection |
| Sidebar | `Enter` | Open selected channel/DM and focus composer |
| Messages | `Up`/`Down`, `PageUp`/`PageDown` | Scroll history (`PageUp` at top triggers `before` pagination) |
| Messages | `End` / `G` | Jump to latest message |
| Composer | `Enter` | Send message (or execute `/command`) |
| Composer | `Shift+Enter` / `Alt+Enter` | Insert newline |
| Composer | `Esc` | Clear input / close overlay |

---

## 5. Configuration & Credentials (v0.1)

- **Primary auth:** `IK_API_TOKEN` environment variable (optionally `--token` is intentionally avoided in CLI args to prevent shell-history leakage).
- **Optional CLI flags (`clap`):**
  - `--workspace <subdomain>`: Pre-select initial workspace.
  - `--lang <en|fr>`: Override auto-detected OS UI language (defaults to OS locale via `sys-locale`, fallback `en`).
  - `--log-file <path>`: Override debug log path (defaults to OS cache/temp dir).
  - `--log-level <level>`: `error` | `warn` | `info` | `debug` (default `info`).
- **Read receipts:** Send `POST /api/v4/channels/members/me/view` when opening a channel or receiving a new message while scrolled to the bottom of the active channel (deduplicated per channel/latest timestamp).
