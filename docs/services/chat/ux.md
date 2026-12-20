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
  - **`NO_COLOR` support:** Honors a non-empty `NO_COLOR` environment variable (`https://no-color.org/`) with a monochrome theme (`Color::Reset` + `REVERSED`/`BOLD`/`DIM` modifiers). `NO_COLOR` always takes precedence over both built-in and custom themes.
  - **Custom `.toml` user themes (`<config_dir>/kerm/themes/<name>.toml`):**
    - Any `.toml` file placed in `<config_dir>/kerm/themes/` is registered by its lowercase filename stem (cannot shadow built-in presets or reserved subcommands `new`/`edit`/`reload`; unreadable or invalid files are logged and skipped).
    - Custom `.toml` themes are self-contained and define `is_light` (boolean), `surface_bg`, `surface_fg`, the 17 TUI color tokens (`accent`, `accent_secondary`, `badge_fg`, `border_active`, `border_inactive`, `divider`, `text`, `text_muted`, `selection_bg`, `selection_fg`, `badge_unread`, `badge_mention`, `status_online`, `status_away`, `status_dnd`, `status_offline`, `error`), and `nick_palette` (array of colors cycled across 6 author slots). Any omitted key falls back to the internal default with a warning logged.
    - Color values accept `#RRGGBB`, `#RRGGBBAA` (2-digit alpha suffix ignored), `#RGB`, named ANSI colors (`"cyan"`, `"light-magenta"`), 256-color indices (`"0"`–`"255"`), or `"reset"`.
    - Run `/theme new <name>` to create a self-contained `.toml` file cloned from the currently active theme (all 21 keys written uncommented), immediately register & activate it, and open it in your OS editor; `/theme edit [name]` to reopen an existing custom theme (or the active custom theme when `[name]` is omitted); and `/theme reload` to apply edits live:

      ```toml
      accent = "#cba6f7"
      border_active = "141"
      text = "reset"
      nick_palette = ["#f38ba8", "#a6e3a1", "#89b4fa", "#f9e2af"]
      ```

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
- **Sidebar:** Pinned top-level `↳ Threads` (with right-aligned unread/mention badge `@N` or `N`) and `✎ Drafts` (with right-aligned combined drafts + scheduled count badge when `> 0`) entries — each showing an active `▎` bar when its dedicated view is open — followed by a blank spacer and collapsible grouped sections (`FAVORITES`, user-ordered custom categories, `CHANNELS`, `DIRECT MESSAGES`, and `MUTED`) separated by 1 blank row, channel prefixes (`#` public, `🔒` private, `●`/`◐`/`○` DM presence), localized `(you)`/`(toi)` suffix on Self-DMs (shown across sidebar, channel header, Quick Switcher, and DM picker), subtle `✎` suffix on channels with an active draft, truncated workspace & channel labels, and right-aligned CRT root-only unread/mention badges (thread replies surface in the dedicated Threads view and never mark the parent channel unread). Drafts auto-save on channel switch or thread close, restore automatically on open, clear after a successful send or `Ctrl+U`/`Esc`, and never overwrite during post editing. kerm sends writes in order for each draft, reloads a workspace’s drafts after its pending writes finish, and restores a draft entry in the Drafts view with an error badge & banner (without repopulating the composer) if a server `DELETE` fails so you can retry with `d`. Custom categories preserve server order and `channel_ids` ordering; server-backed category collapse state (`FAVORITES`, custom categories, `CHANNELS`, `DIRECT MESSAGES`) syncs directly with kChat (`ChannelCategory.collapsed` via `PUT .../categories/:id`, with optimistic UI update and rollback on error) and auto-expands on jump (`Ctrl+K`, `/join`, `g`). Muted custom categories remain in place with a dimmed header + `🔇` indicator and muted child channels (so pressing `m` on the header toggles mute/unmute directly), while individually muted channels outside muted custom categories are grouped into the ephemeral `MUTED` section at the bottom (collapsed by default on startup), rendered dimmed with plain unread badges suppressed while preserving `@mention` alerts on both the collapsed header and expanded rows; set `hide_muted = true` under `[chat]` in `config.toml` to hide the `MUTED` section while keeping muted channels accessible via `Ctrl+K` and `/join`.
- **Deactivated DM read-only guard:** 1-on-1 DMs with deactivated users (`delete_at > 0`) remain readable (including threads and `/commands`), while the channel and thread composers display a read-only indicator/placeholder and block outgoing messages, attachments, thread replies, and scheduled posts with a localized notice.
- **Dedicated Drafts & Scheduled view (`Alt+d` / `/drafts [drafts|scheduled]` / `✎ Drafts`):** Full-height tabbed panel with `Drafts (N)` and `Scheduled (N)` tabs, compact 2-line rows, and live Pusher refresh (`scheduled_post_*`). On the `Drafts` tab: `Enter`/`o` opens the target channel or thread focusing its composer, `d`/`Delete` deletes (or retries a failed delete), `←`/`→` switches tabs, and `Esc` returns to the active channel. On the `Scheduled` tab: failed deliveries show an error badge, attachments show a `📎` count, `Enter`/`e` loads the message into its target channel/thread composer to edit (`Enter` updates via `PUT /api/v4/posts/schedule/{id}`, `Esc` cancels), `r` opens the Schedule modal to reschedule, `s` sends immediately and removes the schedule entry, `d`/`Delete` cancels the scheduled message, and `o` jumps to the target channel/thread.
- **Schedule message modal (`Alt+s` in channel/thread composer, or `r` to reschedule):** Centered rounded modal offering quick local presets (`In 30 minutes`, `In 1 hour`, `Today at 18:00` when still future, `Tomorrow at 09:00`, `Next Monday at 09:00`) and a custom local date/time input (`Tab` to toggle, supporting `+30m`, `in 2h`, `HH:MM`, `tomorrow HH:MM`/`demain HH:MM`, `YYYY-MM-DD HH:MM`, with inline validation). On HTTP `403`, shows a localized plan/permission error without losing composer content.
- **Message reminders (`m` on a non-ephemeral message, and `/reminders` modal):** Pressing `m` on a message in the channel or thread stream opens a centered rounded picker with a 1-line post preview, 5 server presets (`In 30 minutes`, `In 1 hour`, `In 2 hours`, `Tomorrow`, `Next Monday`), and a custom local date/time input (`Tab` to toggle when enabled by the workspace plan via `GET /api/v4/cloud/limits`; shows a muted `[Paid plan]` badge when unavailable; HTTP `403`/`422` keeps the modal open with an inline error). Running `/reminders` opens the centered Reminders modal listing active reminders sorted by due time (with hydrated channel, author, and preview, or `[Message unavailable]` for deleted posts): `Enter`/`o` (or mouse click) jumps to the target channel or thread post, `d`/`Delete` cancels the reminder, and `Esc`/`q` closes the modal.
- **Dedicated Threads view (`Ctrl+T` / `/threads [all|unread]` / `↳ Threads`):** Full-height inbox with `All` and `Unread (N)` tabs, compact 2-line thread rows (author with `nick_palette`, `#channel`/`🔒`/`@user` label, timestamp, 1-line preview, `↳ N rep` + unread count), `before=<threadId>` infinite scroll pagination, and live Pusher updates. On wide terminals (`>= 110` cols) splits `45%` Threads list | `55%` Thread detail pane (showing a quiet placeholder until a thread is opened, never auto-opening on entry); on narrow terminals shows the list or open thread full-width. Supports `Enter` (open in-place without switching channels), `o` (open in parent channel), `m` (toggle read/unread), `a` (mark all read), `f` (unfollow), `i` (focus thread/channel composer), `←`/`→` (switch `All`/`Unread`), and `Esc` (close thread back to list, or leave Threads view back to channel composer).
- **Channel header:** Truncates long topics with `…` and displays a right-aligned `↑ Nl · [End]` badge when scrolled up in history.
- **Message rows:** Author-grouped `▎ <username>  HH:MM` headers (consistent per-author color, 5-minute window that separates human posts from webhook/bot overrides sharing the same creator `user_id`, subtle ` BOT ` pill for webhooks and bot accounts respecting `NO_COLOR`, muted `(edited)` tag when edited), inline ephemeral posts (`┆` muted dotted gutter, localized neutral ` SYSTEM ` / ` SYSTÈME ` pill for system ephemeral replies or bot/override author + ` BOT ` pill for bots/webhooks, italic `(Only visible to you)` header tag, full Markdown + `props.attachments` card rendering, instant local dismiss with `d`, and automatically cleared on channel switch, thread close, or `/clear`), Markdown body (`tui-markdown` with clean markerless headings, muted `─ <lang>` code headers with raw fences hidden, pure-Rust `syntect` foreground-only syntax highlighting on recognized fenced code blocks adapting to dark/light themes and `NO_COLOR`, column-budget `table_width` cell wrapping, un-shredded wide GFM tables & fenced code blocks sliced horizontally with the left gutter pinned and a slim inline scrollbar `◂ ━━━━──── ▸` underneath, clickable OSC 8 hyperlinks, and compact `[label](url)` rendering on supported terminals falling back to `label (url)` on unsupported terminals or `tmux`), resolved Unicode emojis (`emojis`), webhook/integration attachment cards (`props.attachments` with colored accent bar, Markdown text, fields, footer, and `🖼` image indicator), compact 1-level internal kChat permalink quote cards (`metadata.embeds` `type == "permalink"` with `┃ ` accent bar, resolved author + `BOT` badge, 3-line capped Markdown/attachment/file summary or deleted notice, and `#channel` / `🔒 channel` + timestamp footer), grouped emoji reactions (`🚀 2`, highlighted when you reacted), muted system rows (`· <message>  (HH:MM)`), subtle `↳ N rep` thread reply badge, styled attachment placeholders (`[file: <name>]` / `[image: <name>]`), and a bold accented `──── New messages ────` separator above the first unread post when opening a channel with unread activity (persists during the visit, clears on send, channel switch, or `/clear`). Selected messages in the `Messages` pane use a thick accent `┃` bar.
- **Multi-item post picker & media gallery:** On a selected message, `o` (open file/link), `s` (save file), and `g` (jump to permalink) act in one keystroke when a post has a single matching item and open a centered item picker modal (keyboard + mouse wheel/click) when 2+ items exist. Pressing `v` opens the in-TUI media preview modal, supporting `←`/`→` (`h`/`l`) gallery navigation with `(i/N)` counter when a post contains multiple previewable attachments or embed images, and horizontal panning (`←`/`→` on single items, `Shift+←`/`→` or `H`/`L`, horizontal wheel / `Shift+wheel`, plus a bottom horizontal scrollbar) for wide text/Markdown attachments.
- **Loading & empty states:** Subtle Braille spinner (`⠋⠙⠹…`) during workspace/channel loads (zero idle CPU wakeups), action hint on empty channels, and a quiet top divider (`──── History limited by kSuite plan ────`) when `has_limitation == true`.
- **Footer chrome:** Priority-aware status strip (preserves connection state, `mouse: off` indicator when mouse capture is disabled, and own presence on narrow widths by truncating `workspace / #channel` first) and responsive help bar that compacts spacing on 80-column terminals.

---

## 3. Slash Commands

Typed directly in either the main channel composer or the thread reply composer (with unified `/` autocomplete, `Tab`/`Shift+Tab` cycling, `→` ghost acceptance, and `Esc` dismissal):

| Command | Behavior |
| --- | --- |
| `/join <channel>` | Switch to a joined channel by name (fuzzy/prefix match within current workspace), or fall through to the server `/join` command to join an unjoined public channel. |
| `/msg [user] [text]` | Without arguments, open the interactive user search & DM picker modal. With `<user>` (including your own username for a Self-DM), open an existing DM or create a new 1-on-1 DM (with disambiguation picker when multiple users match) and optionally send `[text]` immediately. |
| `/meet [target\|web\|decline\|cancel]` | Start or join a kMeet conference in the active channel (or open thread's parent channel when run in a thread), in a 1-on-1 DM (`@user`), or directly by 10-digit code / `https://` URL. Suspends `kerm-chat` cleanly to hand the terminal to `kerm-meet` (passing the ephemeral JWT via `KERM_MEET_JWT`, `--from-chat`, `--subject`, and `--nick`), then restores the TUI and refreshes channels/messages on exit. Use `/meet web` (or automatic fallback when `kerm-meet` is not installed) to open the clean `https://` room URL (never containing `?jwt=`) in your browser; `/meet decline` and `/meet cancel` manage active channel calls. |
| `/me <action>` | Send an IRC-style action message (`_<action>_`) to the active channel or open thread. |
| `/mute [target]` | Mute the active channel (or open thread's channel when run in a thread), a named channel/DM, or a custom sidebar category. |
| `/unmute [target]` | Unmute the active channel (or open thread's channel when run in a thread), a named channel/DM, or a custom sidebar category. |
| `/search [query]` | Open the Search & Saved modal on the `Search` tab (immediately submits `[query]` when provided). |
| `/saved` | Alias `/flagged`. Open the Search & Saved modal on the `Saved` tab with live client-side fuzzy filtering. |
| `/reminders` | Open the active message reminders modal to jump to reminded posts (`Enter`/`o`) or cancel reminders (`d`/`Delete`). |
| `/threads [all\|unread]` | Open the dedicated Threads view (optionally selecting the `All` or `Unread` tab). |
| `/drafts [drafts\|scheduled]` | Open the dedicated Drafts & Scheduled view (optionally selecting the `Drafts` or `Scheduled` tab). |
| `/schedule [when] [message]` | Schedule a message in the active channel or open thread (e.g. `/schedule +30m Hello`, `/schedule tomorrow 09:00 Update`, `/schedule 2026-12-20 09:00 Launch`; or type a message and press `Alt+s` to open the time picker). |
| `/attach <path\|clipboard>` | Alias `/upload`. Queue a local file or OS clipboard PNG image on the active channel or thread composer (drag & drop onto the terminal also attaches automatically). |
| `/ws [name]` | Open the workspace picker or switch directly to workspace `<name>`. The current workspace stays active while the target loads or refuses access. If the target fails to load, its name appears in the banner. Only a successful switch saves the new workspace to `config.toml`. |
| `/status [online\|away\|dnd\|offline\|:emoji: [text]\|custom <text>\|clear]` | Open the interactive status picker (with `[x]` to clear custom status), set presence, or set/clear a custom emoji + text status (bare `/status custom` prints usage). Quick presence aliases `/online`, `/away`, `/dnd`, and `/offline` are also handled locally. |
| `/theme [name\|new <name>\|edit [name]\|reload]` | Open the live-preview scrollable theme picker (built-in + custom themes, revert on `Esc`), switch directly to `<name>` (persisted to `config.toml`), create & activate a self-contained custom `.toml` cloned from the active theme in your OS editor (`new <name>`), reopen an existing custom theme (`edit [name]`), or reload custom themes live (`reload`). |
| `/keymap [name\|new\|edit\|reload\|update]` | Open the scrollable keymap picker (`Enter` applies & saves to `config.toml`, `Esc` cancels), switch built-in/custom keymaps, scaffold a new custom keymap (`new <name>`), open a custom keymap in your OS editor (`edit [name]`), non-destructively add new actions/sections (`update [name]`), or reload `keymaps/*.toml` live (`reload`). |
| `/mouse [on\|off]` | Toggle or set terminal mouse capture (persisted as `[tui] mouse` in `config.toml`) to allow free native terminal text selection. |
| `/notify [off\|mentions\|all\|test\|channel [target]]` | Open the global notification settings modal (radio mode + checkboxes + backend diagnostics + `t` to test), set trigger mode directly, send a test notification, or open the per-channel notification preferences modal (`channel [target]`, also `n` on a sidebar channel). |
| `/update [daily\|weekly\|startup\|off]` | Check for updates and open the interactive update modal (scrollable release notes + SHA-256 verified self-update or package-manager upgrade hint), or set the passive background check cadence (persisted as `[ui] update_check`). After a self-update, a "What's New" modal is shown once on next launch. |
| `/clear` | Clear local scrollback view (does not delete server messages). |
| `/help` / `/?` / `/shortcuts` | Show keybindings and available commands in a centered modal overlay. |
| `/logout` | Disconnect real-time session, remove stored API tokens (OS keyring and `<config_dir>/kerm/.env`), and return to the onboarding screen. |
| `/quit` / `/q` | Cleanly disconnect Pusher, restore terminal, and exit. |

Prefixing with `//` escapes slash-command parsing and sends a literal leading `/` message in both composers.

**Native & custom kChat server slash commands:**
- On workspace load, `kerm-chat` fetches workspace slash-command suggestions (`GET /api/v4/teams/{team_id}/commands/autocomplete_suggestions`) and merges them into `/` autocomplete below local commands in both the main and thread composers. Local `kerm-chat` commands (including `/mute`, `/search`, `/theme`, `/keymap`, `/mouse`) always take precedence on name/alias collisions.
- Any non-local `/command` (such as `/header`, `/purpose`, `/rename`, `/leave`, `/shrug`, or workspace custom commands) is executed against kChat via `POST /api/v4/commands/execute` (including `root_id` when invoked from a thread composer), followed by an immediate channel refresh. `/leave` is blocked inside reply threads with an error banner and executes via the server command from the main channel composer (automatically falling back to another channel afterward).
- Ephemeral responses (`response_type == "ephemeral"` or omitted, and real-time Pusher `ephemeral_message` events such as bot or integration feedback) render inline in the active channel or open thread with a muted `┆` gutter, `(Only visible to you)` header tag, and full Markdown + `props.attachments` card support; press `d` on a selected ephemeral post to dismiss it locally (ephemeral posts are also cleared on channel switch, thread close, or `/clear`, while surviving live channel/thread refreshes). Redirect (`goto_location`) and interactive-dialog (`trigger_id`, e.g. `/poll`) responses display informational notices without auto-opening URLs.
- Web-only UI commands (`/settings`, `/collapse`, `/expand`) are rejected locally with a notice; a bare `/` or a server HTTP `404` surfaces the standard unknown-command error.

---

## 4. Keybindings & Mouse

All keyboard presets (`default`, `vim`, `vscode`), named custom keymaps (`<config_dir>/kerm/keymaps/<name>.toml`), multi-key chords, and complete action tables for `kerm-chat` (`[common.*]` and `[chat.*]`) are documented in **[`docs/keybindings.md`](../../keybindings.md)**.

### `kerm-chat` Mouse & Pointer Interactions

| Context | Input | Action |
| --- | --- | --- |
| Sidebar | Left-click | Open `↳ Threads`, open `✎ Drafts`, collapse/expand a section header, or open a channel/DM |
| Threads / Drafts views | Left-click / Mouse wheel | Click tabs (`All`/`Unread` or `Drafts`/`Scheduled`) to switch, click a row to open/edit, or scroll the list |
| Messages / Thread | Left-click | Select message (auto-scrolls to keep selection visible); clicking `◂`, `▸`, or the track of an inline horizontal scrollbar pans that wide post |
| Messages / Thread | Mouse wheel | Scroll history line-by-line (3 lines per notch); horizontal wheel or `Shift+wheel` pans wide tables & code blocks under the cursor |
| Messages / Thread | `Shift+drag` / `Option+drag` | Bypass mouse capture in most terminals for native partial text selection (or run `/mouse off`) |
| Composer | Drag & Drop | Drop a local file onto the terminal to queue an attachment (`Esc` removes, `Enter` uploads & sends) |
| Modals | Outside click | Close or revert the active modal |

---

## 5. Configuration, Onboarding & Credentials

- **Interactive onboarding:** Launching `kerm-chat` without a token (or with an invalid/expired token, or after `/logout`) opens a centered in-TUI setup view with a direct link to the token manager (`https://manager.infomaniak.com/v3/ng/profile/user/token/list`, scope `kchat`), masked token input with bracketed paste, live verification with actionable diagnostics (`401` invalid/expired vs `403` missing scope vs network), and a 2-field form (`Tab` / `Shift+Tab` switches focus between the API token input and the 3-option token storage radio group, where `↑`/`↓`/`Space` selects **OS keyring (recommended)** — always pre-selected by default, or **OS keyring (strict)** when `[auth] backend = "keyring"` is configured — **`.env` file** (`<path>`), or **Do not save (this session only)**; `Enter` submits from either field). Choosing a persistent option saves both the token and `[auth] backend` in `config.toml` on successful login; choosing session-only leaves `[auth]` untouched.
- **Token resolution & storage (via `kerm-core` `SecretStore`):** Configured via `[auth] backend = "auto" | "keyring" | "env"` (default `auto`; see [`docs/architecture.md`](../../architecture.md#2-shared-configuration--token-resolution-kerm-core) for full precedence and post-save `.env` cleanup).
- **Persistent user preferences (`<config_dir>/kerm/config.toml`):** Saves shared `[ui]` (`theme`, `lang`, `update_check` — `daily` default | `weekly` | `startup` | `off`), `[tui]` (`keymap`, `mouse`), `[auth]` (`backend` — `auto` default | `keyring` | `env`), and `[chat]` (`workspace`, `hide_muted`, plus `[chat.notifications]` with `mode`, `desktop`, `bell`, `title_badge`, `preview`) across restarts while preserving other service sections. Named custom keymaps live in `<config_dir>/kerm/keymaps/<name>.toml` (see [`docs/keybindings.md`](../../keybindings.md)).
- **Optional CLI flags (`clap`):**
  - *Override & persist into `config.toml`:*
    - `--workspace <subdomain>`: Pre-select initial workspace.
    - `--theme <name>`: Select a built-in (`charm`, `tokyo`, `laurent`, `light`) or custom `.toml` theme from `<config_dir>/kerm/themes/` (default `charm`).
    - `--keymap <name>`: Select built-in preset (`default`, `vim`, `vscode`) or custom keymap stem from `keymaps/` (default `default`).
    - `--lang <en|fr>`: Override auto-detected OS UI language (defaults to OS locale via `sys-locale`, fallback `en`).
  - *Session-only (not persisted):*
    - `--logout`: Clear stored API tokens from the OS keyring and `<config_dir>/kerm/.env`, print a confirmation (noting if a shell env var is still set), and exit.
    - `--update`: Run a CLI update check & SHA-256-verified self-update (or print the package-manager upgrade hint) and exit.
    - `--log-file <path>`: Override debug log path (defaults to `<data_dir>/kerm-chat.log` in the OS local data directory).
    - `--log-level <level>`: `error` | `warn` | `info` | `debug` (default `info`).
- **Disable passive update checks (`KERM_NO_UPDATE_CHECK`):** Set any non-empty value (e.g. `KERM_NO_UPDATE_CHECK=1`) to suppress passive background update checks without modifying `config.toml`.
- **Graphics protocol override (`KERM_GRAPHICS`):** Auto-detects Kitty / Sixel / half-block rendering for in-TUI image previews; override with `KERM_GRAPHICS=kitty|sixel|halfblocks|off|none`.
- **Read receipts (focus-aware):** Send `POST /api/v4/channels/members/me/view` when opening a channel or receiving a new message while the terminal window is focused and scrolled to the bottom of the active channel (deduplicated per channel/latest post). While unfocused (`FocusLost`), receipts are deferred and flushed immediately on `FocusGained`.
- **Notifications & tab title badge:** Hybrid delivery auto-detected from environment (`OSC 99` on Kitty, `OSC 777` on Ghostty/WezTerm/VTE/foot, `OSC 9` on iTerm2/Warp/SSH, native OS via `notify-rust` on local terminals such as Windows Terminal/Alacritty/Apple Terminal), optional terminal bell (`BEL`), Markdown-stripped notification previews, per-channel 3-second cooldown, automatic suppression for the currently viewed channel/thread while focused (other channels and unviewed views still notify), DND/OOO presence, muted channels, system/ephemeral notices, self-authored posts, and known unfollowed CRT threads (unless `@mentioned`), per-channel server preferences modal (`/notify channel [target]` or sidebar `n` — configuring mute/`mark_unread`, `desktop`, `desktop_threads`, `push`, `push_threads`, `ignore_channel_mentions`, and `channel_auto_follow_threads`, with local notification filtering honoring `desktop`, `desktop_threads`, `ignore_channel_mentions`, and `channel_auto_follow_threads`), and dynamic `(N) kerm-chat` `OSC 0` tab title badge (reset cleanly on exit or panic). Inside `tmux`, enable `set -g focus-events on` and `set -g allow-passthrough on` for focus tracking and OSC notifications.
