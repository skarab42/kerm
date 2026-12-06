# kirck v0.1 UX Specification

## 1. Design Direction & Themes

**100% Charm (`charm.land` — Crush / Glow / Soft Serve) aesthetic:**
- Frameless, breathable open layout: a single subtle vertical divider between sidebar and chat, generous margins, pill brand header (` kirck `), and an open `┃`-accented composer—no heavy nested boxes.
- Modern author-grouped message stream (`▎ alice  14:23` with 5-minute grouping, Markdown via `tui-markdown`, Unicode emojis via `emojis`), dismissible error toast (`[Esc]`, technical details logged to `kirck.log`), and Charm keycap help bar (`[Tab] Focus • [↑/↓] Navigate • ...`).
- **Semantic Theme System (zero hardcoded widget colors):**
  - Built-in themes selectable via `--theme <name>` (persisted in `config.toml`):
    - `charm` *(default)*: Adaptive terminal background with soft lavender, cyan, mint, and coral accents.
    - `tokyo`: Tokyo Night-inspired palette (indigo, ice cyan, sage, rose).
    - `retro`: Classic Nintendo-inspired palette (three warm cream/beige/taupe tones + Famicom burgundy and Game Boy olive).
  - Custom `.toml` user theme files planned for M4.

---

## 2. Screen Layout

```text
  kirck   workspace-name  │  # general   Topic or channel header
                          │ ────────────────────────────────────────────────────
  FAVORITES               │               ──── 2026-12-06 ────
▎ # general               │
  # dev               3   │  ▎ alice  14:10
                          │  ▎ Salut ! On déploie la **v0.1** ?
  CHANNELS                │
  # random                │  ▎ bob  14:11
  # ops              @1   │  ▎ Carrément 🚀
                          │  ▎ `cargo test --workspace` est au vert.
  DIRECT MESSAGES         │  ▎ ↳ 2 rep
  ● alice                 │  ▎ [file: report.pdf]
  ○ charlie           1   │
                          │  · alice joined #general  (14:12)
                          │ ────────────────────────────────────────────────────
                          │  ┃ Message #general...
────────────────────────────────────────────────────────────────────────────────
  ● workspace-name / #general  •  24 msgs

 [↵] Send  [Shift+↵] New line  [Tab] Focus  [Alt+↑/↓] Switch  [Ctrl+C] Quit
```

### Visual Conventions (v0.1)

- **Message rows:** Author-grouped `▎ <username>  HH:MM` headers (consistent per-author terminal color, 5-minute grouping window) followed by `▎ `-prefixed Markdown-rendered body (`tui-markdown`) and resolved Unicode emojis (`emojis`).
- **System posts (`system_*`):** Muted dim row (`· <message>  (HH:MM)`).
- **Threads (deferred to M4):** Filter reply posts (`root_id != ""`) from the main stream and show a subtle `↳ N rep` badge on root messages with `reply_count > 0`.
- **Attachments & custom emojis (KISS):** Render `[file: <name>]` / `[image: <name>]` and `:custom_emoji:` as styled placeholders.
- **Plan history cap:** When `has_limitation == true` and no older posts remain, display a quiet separator line at the top of the stream (`──── History limited by kSuite plan ────`).

---

## 3. Slash Commands (v0.1)

Typed directly in the bottom composer:

| Command | Behavior |
| --- | --- |
| `/join <channel>` | Switch to a channel by name (fuzzy/prefix match within current workspace). |
| `/msg <user> [text]` | Open an existing DM with `<user>` (and optionally send `[text]` immediately). |
| `/me <action>` | Send an IRC-style action message (`_<action>_`). |
| `/ws [name]` | List workspaces or switch to workspace `<name>` (persisted to `config.toml`). |
| `/theme [charm\|tokyo\|retro]` | Show active theme or hot-swap theme live (persisted to `config.toml`). |
| `/clear` | Clear local scrollback view (does not delete server messages). |
| `/help` / `/?` | Show keybindings and available commands in a centered modal overlay. |
| `/quit` / `/q` | Cleanly disconnect Pusher, restore terminal, and exit. |

Prefixing with `//` escapes slash-command parsing and sends a literal leading `/` message. Unknown `/command` inputs are blocked locally with an error notice.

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
| Composer | `Up` / `Down` | Browse session input/command history (preserves unsent draft) |
| Composer | `Tab` | Autocomplete `/command` and arguments (or cycle focus when not completing) |
| Composer | `Esc` | Clear input / close overlay |

---

## 5. Configuration, Onboarding & Credentials (v0.1)

- **Interactive Charm onboarding:** Launching `kirck` without a token (or with an invalid/expired token) opens a centered in-TUI setup card with a direct link to the Infomaniak API token manager (`https://manager.infomaniak.com/v3/ng/profile/user/token/list`, scope `kchat`), masked token input with bracketed paste, live verification with actionable diagnostics (`401` invalid/expired vs `403` missing scope vs network), and an optional save checkbox.
- **Token resolution precedence:**
  1. `IK_API_TOKEN` environment variable.
  2. Local `.env` file (`dotenvy`).
  3. `<config_dir>/.env` (written when saving from onboarding; `0600` on Unix).
- **Persistent user preferences (`<config_dir>/config.toml` via `directories` + `toml`):** Saves `theme`, `lang`, and default `workspace` across restarts.
- **Optional CLI flags (`clap`, override & persist into `config.toml`):**
  - `--workspace <subdomain>`: Pre-select initial workspace.
  - `--theme <charm|tokyo|retro>`: Select built-in UI theme (default `charm`).
  - `--lang <en|fr>`: Override auto-detected OS UI language (defaults to OS locale via `sys-locale`, fallback `en`).
  - `--log-file <path>`: Override debug log path (defaults to OS cache/temp dir).
  - `--log-level <level>`: `error` | `warn` | `info` | `debug` (default `info`).
- **Read receipts:** Send `POST /api/v4/channels/members/me/view` when opening a channel or receiving a new message while scrolled to the bottom of the active channel (deduplicated per channel/latest timestamp).
