# `kerm-chat` UX Specification

## 1. Design Direction & Themes

**Design direction** *(loosely inspired by Charm's open terminal layouts)*:
- Breathable open layout with a single subtle vertical divider (`│` / `┃`), horizontal focus rules (`─` / `━`), pill brand header (` kerm-chat `), and zero heavy nested boxes.
- Author-grouped message stream (`▎ alice  14:23` with 5-minute grouping, Markdown via `tui-markdown`, Unicode emojis via `emojis`), anchored error/info toasts (`[Esc]`, technical details logged to `kerm-chat.log`), and a responsive keycap help bar.
- **Layout stability & minimum size:**
  - Terminals smaller than `60×16` display a centered, localized resize notice instead of breaking layout or clipping modals.
  - A fixed 1-line transient slot above the composer divider holds typing indicators, while slash completions and error/info toasts render as anchored overlays (`Clear`)—preventing the message stream from jumping.
- **Semantic Theme System (zero hardcoded widget colors):**
  - Built-in presets selectable via `--theme <name>` or interactive `/theme` modal (persisted in `config.toml`):
    - `charm` *(default)*: Adaptive terminal background with soft lavender, cyan, mint, and coral accents.
    - `tokyo`: Tokyo Night-inspired palette (indigo, ice cyan, sage, rose).
    - `laurent`: Warm vintage palette (warm cream/beige/taupe + burgundy and olive).
    - `light`: High-contrast daylight palette tuned for light terminal backgrounds.
  - **`NO_COLOR` support:** Honors a non-empty `NO_COLOR` environment variable (`https://no-color.org/`) with a monochrome theme (`Color::Reset` + `REVERSED`/`BOLD`/`DIM` modifiers).
  - Custom `.toml` user theme files planned in M4.

---

## 2. Screen Layout

```text
  kerm-chat  workspace-name │  # general   Topic or channel header     ↑ 12l · [End]
                          │ ───────────────────────────────────────────────────────
  FAVORITES               │               ──── 2026-12-06 ────
▎ # general               │
  # dev                3  │  ▎ alice  14:10
                          │  ▎ Salut ! On déploie la **v0.1** ?
  CHANNELS                │
  # random                │  ▎ bob  14:11
  # ops               @1  │  ▎ Carrément 🚀
                          │  ▎ `cargo test --workspace` est au vert.
  DIRECT MESSAGES         │  ▎ ↳ 2 rep
  ● alice                 │  ▎ [file: report.pdf]
  ○ charlie            1  │
                          │  · alice joined #general  (14:12)
                          │  bob is typing...
                          │ ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
                          │  Message #general...
───────────────────────────────────────────────────────────────────────────────────
  ● workspace-name / #general  •  24 msgs  •  ● alice

 [↵] Send  [Shift+↵] New line  [Ctrl+K] Jump  [Tab] Focus  [/?] Help  [Ctrl+C] Quit
```

### Visual Conventions

- **Focus indicators:** Active pane uses thick accent rules (`┃` on sidebar divider, `━` under channel header for Messages, `━` above composer for Composer).
- **Sidebar:** Collapsible grouped sections (`FAVORITES`, user-ordered custom categories, `CHANNELS`, `DIRECT MESSAGES`, `DRAFTS`, `UNREAD THREADS`, and `MUTED`) separated by 1 blank row, channel prefixes (`#` public, `🔒` private, `●`/`◐`/`○` DM presence), subtle `✎` suffix on channels with an active draft, truncated workspace & channel labels, and right-aligned unread/mention badges. `DRAFTS` (omitted when empty) lists server-synced channel (`✎ #channel: …`) and thread (`✎ ↳ #channel: …`) drafts sorted by most recently updated; drafts auto-save on channel switch or thread close, restore automatically on open, clear after a successful send or `Ctrl+U`/`Esc`, and never overwrite during post editing. kerm sends writes in order for each draft, reloads a workspace’s drafts after its pending writes finish, and restores a draft entry in `DRAFTS` with an error banner (without repopulating the composer) if a server `DELETE` fails so you can retry with `d`. Custom categories preserve server order and `channel_ids` ordering, persist collapse state to `collapsed_sections`, and auto-expand on jump (`Ctrl+K`, `/join`, `g`). Muted channels (per-channel or muted category) are grouped into `MUTED` at the bottom (collapsed by default on startup), rendered dimmed with plain unread badges suppressed while preserving `@mention` alerts on both the collapsed header and expanded rows; set `hide_muted = true` under `[chat]` in `config.toml` to hide the `MUTED` section while keeping muted channels accessible via `Ctrl+K` and `/join`.
- **Channel header:** Truncates long topics with `…` and displays a right-aligned `↑ Nl · [End]` badge when scrolled up in history.
- **Message rows:** Author-grouped `▎ <username>  HH:MM` headers (consistent per-author color, 5-minute window that separates human posts from webhook/bot overrides sharing the same creator `user_id`, subtle ` BOT ` pill for webhooks and bot accounts respecting `NO_COLOR`, muted `(edited)` tag when edited), Markdown body (`tui-markdown`), resolved Unicode emojis (`emojis`), webhook/integration attachment cards (`props.attachments` with colored accent bar, Markdown text, fields, footer, and `🖼` image indicator), compact 1-level internal kChat permalink quote cards (`metadata.embeds` `type == "permalink"` with `┃ ` accent bar, resolved author + `BOT` badge, 3-line capped Markdown/attachment/file summary or deleted notice, and `#channel` / `🔒 channel` + timestamp footer), grouped emoji reactions (`🚀 2`, highlighted when you reacted), muted system rows (`· <message>  (HH:MM)`), subtle `↳ N rep` thread reply badge, styled attachment placeholders (`[file: <name>]` / `[image: <name>]`), and a bold accented `──── New messages ────` separator above the first unread post when opening a channel with unread activity (persists during the visit, clears on send, channel switch, or `/clear`). Selected messages in the `Messages` pane use a thick accent `┃` bar.
- **Loading & empty states:** Subtle Braille spinner (`⠋⠙⠹…`) during workspace/channel loads (zero idle CPU wakeups), action hint on empty channels, and a quiet top divider (`──── History limited by kSuite plan ────`) when `has_limitation == true`.
- **Footer chrome:** Priority-aware status strip (preserves connection state, `mouse: off` indicator when mouse capture is disabled, and own presence on narrow widths by truncating `workspace / #channel` first) and responsive help bar that compacts spacing on 80-column terminals.

---

## 3. Slash Commands

Typed directly in the bottom composer:

| Command | Behavior |
| --- | --- |
| `/join <channel>` | Switch to a channel by name (fuzzy/prefix match within current workspace). |
| `/msg [user] [text]` | Without arguments, open the interactive user search & DM picker modal. With `<user>`, open an existing DM or create a new 1-on-1 DM (with disambiguation picker when multiple users match) and optionally send `[text]` immediately. |
| `/me <action>` | Send an IRC-style action message (`_<action>_`). |
| `/mute [target]` | Mute the active channel (no argument), a named channel/DM, or a custom sidebar category. |
| `/unmute [target]` | Unmute the active channel (no argument), a named channel/DM, or a custom sidebar category. |
| `/search [query]` | Open the Search & Saved modal on the `Search` tab (immediately submits `[query]` when provided). |
| `/saved` | Alias `/flagged`. Open the Search & Saved modal on the `Saved` tab with live client-side fuzzy filtering. |
| `/attach <path\|clipboard>` | Alias `/upload`. Queue a local file or OS clipboard PNG image on the composer (drag & drop onto the terminal also attaches automatically). |
| `/ws [name]` | Open the workspace picker or switch directly to workspace `<name>`. The current workspace stays active while the target loads or refuses access. If the target fails to load, its name appears in the banner. Only a successful switch saves the new workspace to `config.toml`. |
| `/status [online\|away\|dnd\|offline\|:emoji: text\|custom text\|clear]` | Open the interactive status picker (with `[x]` to clear custom status), set presence, or set/clear a custom emoji + text status. |
| `/theme [charm\|tokyo\|laurent\|light]` | Open the live-preview theme picker (revert on `Esc`) or switch theme directly (persisted to `config.toml`). |
| `/mouse [on\|off]` | Toggle or set terminal mouse capture (persisted as `[ui] mouse` in `config.toml`) to allow free native terminal text selection. |
| `/notify [off\|mentions\|all\|test]` | Open the interactive notification settings modal (radio mode + checkboxes + backend diagnostics + `t` to test), set trigger mode directly, or send a test notification. |
| `/clear` | Clear local scrollback view (does not delete server messages). |
| `/help` / `/?` | Show keybindings and available commands in a centered modal overlay. |
| `/quit` / `/q` | Cleanly disconnect Pusher, restore terminal, and exit. |

Prefixing with `//` escapes slash-command parsing and sends a literal leading `/` message. Unknown `/command` inputs are blocked locally with an error notice.

---

## 4. Keybindings & Mouse

| Context | Input | Action |
| --- | --- | --- |
| Global | `Ctrl+C` | Quit cleanly |
| Global | `Tab` / `Shift+Tab` | Cycle focus (Composer ↔ Sidebar ↔ Messages, plus Thread panes when open) |
| Global | `Alt+Up` / `Alt+Down` | Previous / next channel (IRC-style fast switch) |
| Global | `Ctrl+K` | Quick channel/DM switcher filter (also lists cached workspace users with a `New DM` tag to start a 1-on-1 DM directly) |
| Global | `Ctrl+F` | Open Search & Saved modal (live 300ms debounced search-as-you-type on `Search`, fuzzy filter on `Saved`, full cursor editing, `Tab` switches tabs, `Enter` searches immediately or jumps to post, `Ctrl+D` unsaves on `Saved`, `Esc` closes) |
| Sidebar | `Up`/`Down` or `j`/`k` | Move selection across section headers, channels, DMs, drafts, and unread threads |
| Sidebar | `Enter` / Left-click | Collapse/expand a section header, open a channel/DM, open a draft (focusing its composer), or open an unread thread |
| Sidebar | `d` | Delete selected draft from `DRAFTS` (clears matching open composer for active drafts and deletes/retries deletion on server) |
| Sidebar | `Space` | Collapse/expand a section header |
| Sidebar | `Left`/`h` or `Right`/`l` | Collapse/expand section header, jump to parent header (`h`), or jump to Messages (`l`) |
| Sidebar | `m` | Toggle mute state on the selected channel, DM, or custom category header |
| Messages | `Up`/`Down` or `j`/`k`, Left-click | Select previous / next message (auto-scrolls to keep selection visible) |
| Messages | `PageUp`/`PageDown` | Scroll by full viewport page (auto-prefetches older posts via `before` near top, or newer posts via `after` when detached) |
| Messages | Mouse wheel | Scroll history line-by-line (3 lines per notch) |
| Messages | `End` / `G` | Jump to latest message and clear selection (reloads live tail if viewing a historical `around` window) |
| Messages | `Left`/`h` or `Right`/`l` | Jump focus directly to Sidebar (`Left`/`h`) or an already-open Thread (`Right`/`l`) |
| Messages | `Enter` / `t` | Open thread for selected message (adaptive split `>= 110` cols or dedicated view `< 110` cols) and focus thread composer |
| Messages | `g` | Jump in-app to the original message of a same-workspace kChat permalink embed (switches channel / opens thread if needed) |
| Messages | `e` | Edit selected own message in the composer (`PUT /api/v4/posts/:id/patch`) |
| Messages | `d` | Delete selected own message (with confirmation modal) |
| Messages | `r` | Open filterable emoji reaction picker to toggle reactions on the selected message |
| Messages | `y` | Copy selected message text (or webhook attachment summary) to clipboard via OSC 52 + native OS clipboard |
| Messages | `b` | Save/unsave (bookmark/flag) the selected message |
| Messages | `Shift+drag` / `Option+drag` | Bypass mouse capture in most terminals for native partial text selection (or run `/mouse off`) |
| Messages | `v` / `o` / `s` | Preview media/text/OpenGraph or webhook image in-TUI (`v`), open non-executable file or link in OS app (`o`), or save file to Downloads (`s`) |
| Messages | `Esc` | Dismiss active banner or clear message selection |
| Composer | `Enter` | Send message, save active edit, or execute `/command` |
| Composer | `Ctrl+E` | Edit your latest message in the active channel |
| Composer | `Ctrl+U` | Clear composer input and reset history navigation |
| Composer | `Ctrl+V` / Drag & Drop | Paste an image from the OS clipboard or drop a local file to queue an attachment (`Esc` removes, `Enter` uploads & sends) |
| Composer | `Shift+Enter` / `Alt+Enter` / `Ctrl+J` | Insert newline (`Ctrl+J` universal fallback) |
| Composer | `Alt+Backspace` (`Option+Backspace`) / `Ctrl+Backspace` | Delete previous word (`Alt+Delete` / `Ctrl+Delete` deletes next word) |
| Composer | `Up` / `Down` | Browse prefix-filtered input/command history (preserves unsent draft; non-message slash commands persisted to `<config_dir>/kerm/chat-history`; messages and message-bearing commands isolated across account switches) |
| Composer | `Tab` / `Shift+Tab` | Fuzzy autocomplete `/command` + arguments (single-line) or inline `@mention` (0+ chars) and `:emoji:` (2+ chars, Unicode + custom) forward/backward — works multi-line and in post-edit mode (or cycles focus when not completing) |
| Composer | `Right` (at end of line) | Accept inline ghost-text completion (`/command`, `@mention`, or `:emoji:`) |
| Thread | `Enter` (in composer) | Send reply in thread (`root_id`) or save active in-thread edit; `Shift+Enter` / `Alt+Enter` / `Ctrl+J` inserts newline |
| Thread | `Tab` / `Shift+Tab`, `Right` (in composer) | Fuzzy autocomplete inline `@mention` and `:emoji:` tokens forward/backward or accept ghost text (or cycle focus when not completing) |
| Thread | `Up`/`Down` or `j`/`k`, Left-click | Select previous / next post in thread (auto-paginates older replies via `fromPost` + `direction=up`) |
| Thread | `e` / `d` / `r` / `y` / `b` / `g` / `v` / `o` / `s` | Edit own post, delete own post, toggle reactions, copy text (`y`), save/unsave (`b`), jump to linked permalink (`g`), preview media (`v`), open (`o`), or save (`s`) |
| Thread | `PageUp`/`PageDown`, `End`/`G`, wheel | Scroll thread replies |
| Thread | `Esc` | Dismiss active banner or completion strip, cancel edit, clear selection/input, or close Thread panel and return to Messages |
| Composer / Modals | `Esc` / Outside click | Dismiss banner, hide completion strip, clear input, or close/revert active modal |

---

## 5. Configuration, Onboarding & Credentials

- **Interactive onboarding:** Launching `kerm-chat` without a token (or with an invalid/expired token) opens a centered in-TUI setup view with a direct link to the token manager (`https://manager.infomaniak.com/v3/ng/profile/user/token/list`, scope `kchat`), masked token input with bracketed paste, live verification with actionable diagnostics (`401` invalid/expired vs `403` missing scope vs network), and an optional save checkbox.
- **Token resolution precedence (via `kerm-core` `SecretStore`):**
  1. `KERM_CHAT_API_TOKEN` environment variable (service-specific override).
  2. `KERM_API_TOKEN` environment variable (shared default; falls back to legacy `IK_API_TOKEN`).
  3. Local `.env` file (`dotenvy`, same key precedence).
  4. `<config_dir>/kerm/.env` (written when saving from onboarding; `0700` dir / `0600` file on Unix).
- **Persistent user preferences (`<config_dir>/kerm/config.toml`):** Saves shared `[ui]` (`theme`, `lang`, `mouse`), `[auth]` (`backend`), and `[chat]` (`workspace`, `collapsed_sections`, `hide_muted`, plus `[chat.notifications]` with `mode`, `desktop`, `bell`, `title_badge`, `preview`) across restarts while preserving other service sections.
- **Optional CLI flags (`clap`):**
  - *Override & persist into `config.toml`:*
    - `--workspace <subdomain>`: Pre-select initial workspace.
    - `--theme <charm|tokyo|laurent|light>`: Select built-in UI theme (default `charm`).
    - `--lang <en|fr>`: Override auto-detected OS UI language (defaults to OS locale via `sys-locale`, fallback `en`).
  - *Session-only (not persisted):*
    - `--log-file <path>`: Override debug log path (defaults to `<data_dir>/kerm-chat.log` in the OS local data directory).
    - `--log-level <level>`: `error` | `warn` | `info` | `debug` (default `info`).
- **Graphics protocol override (`KERM_GRAPHICS`):** Auto-detects Kitty / Sixel / half-block rendering for in-TUI image previews; override with `KERM_GRAPHICS=kitty|sixel|halfblocks|off|none`.
- **Read receipts (focus-aware):** Send `POST /api/v4/channels/members/me/view` when opening a channel or receiving a new message while the terminal window is focused and scrolled to the bottom of the active channel (deduplicated per channel/latest post). While unfocused (`FocusLost`), receipts are deferred and flushed immediately on `FocusGained`.
- **Notifications & tab title badge:** Hybrid delivery auto-detected from environment (`OSC 99` on Kitty, `OSC 777` on Ghostty/WezTerm/VTE/foot, `OSC 9` on iTerm2/Warp/SSH, native OS via `notify-rust` on local terminals such as Windows Terminal/Alacritty/Apple Terminal), optional terminal bell (`BEL`), per-channel 3-second cooldown, automatic suppression while focused/DND/muted/self-authored, and dynamic `(N) kerm-chat` `OSC 0` tab title badge (reset cleanly on exit or panic). Inside `tmux`, enable `set -g focus-events on` and `set -g allow-passthrough on` for focus tracking and OSC notifications.
