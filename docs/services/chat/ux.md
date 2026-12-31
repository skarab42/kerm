# `kerm-chat` UX Specification

**Contents:** [1. Design Direction & Themes](#1-design-direction--themes) · [2. Screen Layout & Views](#2-screen-layout--views) · [3. Slash Commands](#3-slash-commands) · [4. Keybindings & Mouse](#4-keybindings--mouse) · [5. Configuration, Onboarding & Notifications](#5-configuration-onboarding--notifications)

---

## 1. Design Direction & Themes

**Design direction** *(loosely inspired by Charm's open terminal layouts)*:
- Breathable, edge-to-edge 4-band open layout with tonal surface elevation (`surface_panel` sidebar, `surface_base` workspace, `surface_input` main headers & composers, `surface_elevated` split thread header & frameless modals with `┃` left accent bar), zero heavy nested boxes, and clean `│`/`─`/`━` fallback dividers in transparent and `NO_COLOR` modes.
- Author-grouped message stream (`▎ alice  14:23` with 5-minute grouping, Markdown via `tui-markdown`, Unicode emojis via `emojis`), anchored error/info toasts (`Esc Dismiss`, technical details logged to `kerm-chat.log`), and a responsive bracketless keycap help bar.
- **Layout stability & minimum size:**
  - Terminals smaller than `60×16` display a centered, localized resize notice instead of breaking layout or clipping modals.
  - A fixed 1-line transient slot above the composer divider holds typing and voice-recording indicators (combined with `·` when both are active, sanitized and width-truncated), while slash completions and error/info toasts render as anchored overlays (`Clear`)—preventing the message stream from jumping. When a modal overlay is open, active error/info toasts render above the modal anchored to the bottom edge so in-modal actions (`y`, `o`, `s`, and error notices) stay immediately visible.
- **Semantic Theme System (zero hardcoded widget colors):**
  - Built-in presets selectable via `--theme <name>` or interactive `/theme` modal (persisted in `config.toml`, with dark/light polarity tags and 4-dot palette swatches) — **7 paired dark/light families (14 presets)** calibrated against `kerm-app::theme::contrast`:
    - `kerm` *(default)* / `kerm-light`: Native `kerm` hardware slate & daylight paper with signature violet and brand accents.
    - `laurent` / `laurent-light`: Warm vintage editorial palettes (espresso/cream & parchment linen + burgundy and olive).
    - `mono` / `mono-light`: High-contrast Swiss editorial monochrome (charcoal & matte paper with restrained steel accent).
    - `alpine` / `alpine-light`: Cool Swiss alpine palettes (alpine slate & glacial snow + frost blue, spruce green, amber).
    - `catppuccin-mocha` / `catppuccin-latte`: Catppuccin dark & light palettes *(MIT — Catppuccin)*.
    - `tokyo-night` / `tokyo-day`: Tokyo Night dark & light palettes *(MIT — Tokyo Night)*.
    - `rose-pine` / `rose-pine-dawn`: Rosé Pine dark & light palettes *(MIT — Rosé Pine)*.
  - **Automatic Light/Dark Switching (DEC Mode 2031):** Enabled by default (`[ui] theme_auto = true` in `config.toml`). On terminals supporting `CSI ? 2031 h` (Ghostty, Kitty, WezTerm, Contour, foot, iTerm2, Windows Terminal), `kerm` automatically switches the active theme family between its dark and light counterparts on startup and live OS appearance changes (e.g. `kerm` ↔ `kerm-light`, `tokyo-night` ↔ `tokyo-day`), syncing `OSC 11` background color on redraw and preserving `NO_COLOR`. On terminals that do not report color scheme, the configured theme stays unchanged. Explicitly selecting an opposite-polarity theme disables `theme_auto`; toggle anytime via `/theme auto [on|off]`, pressing `a` inside the `/theme` picker, or launching with `--theme auto`.
  - **`NO_COLOR` support:** Honors a non-empty `NO_COLOR` environment variable (`https://no-color.org/`) with a monochrome theme (`Color::Reset` + `REVERSED`/`BOLD`/`DIM` modifiers). `NO_COLOR` always takes precedence over both built-in and custom themes.
  - **`NO_MOTION` / `REDUCED_MOTION` accessibility mode:** Honors a present and non-empty `NO_MOTION` or `REDUCED_MOTION` environment variable (mirroring `NO_COLOR`) or `[ui] reduced_motion = true` in `config.toml`. Replaces animated Braille spinners with a static single-cell `⋯` fallback, suppresses decorative animation ticks (while keeping functional typing-expiry and search/member debounce timers active), pauses animated GIF/WebP previews on frame 0, and switches the terminal cursor to a steady non-blinking style.
  - **Custom `.toml` user themes (`<config_dir>/kerm/themes/<name>.toml`):**
    - Any `.toml` file placed in `<config_dir>/kerm/themes/` is registered by its lowercase filename stem (cannot shadow built-in presets or reserved subcommands `auto`/`new`/`edit`/`reload`; unreadable or invalid files are logged and skipped). Custom themes named `<name>` (or `<name>-dark`) with `is_light = false` and `<name>-light` with `is_light = true` automatically pair for Mode 2031 dark/light switching; unpaired custom themes remain untouched.
    - Custom `.toml` themes are self-contained and define `is_light` (boolean), `surface_bg`, `surface_fg`, 4 optional tonal surface elevation tokens (`surface_base`, `surface_panel`, `surface_input`, `surface_elevated` — omit or set to `"reset"` for transparent terminal mode), the 17 TUI color tokens (`accent`, `accent_secondary`, `badge_fg`, `border_active`, `border_inactive`, `divider`, `text`, `text_muted`, `selection_bg`, `selection_fg`, `badge_unread`, `badge_mention`, `status_online`, `status_away`, `status_dnd`, `status_offline`, `error`), and `nick_palette` (array of colors cycled across 6 author slots). Any omitted key falls back to the internal default with a warning logged.
    - Color values accept `#RRGGBB`, `#RRGGBBAA` (2-digit alpha suffix ignored), `#RGB`, named ANSI colors (`"cyan"`, `"light-magenta"`), 256-color indices (`"0"`–`"255"`), or `"reset"`.
    - Run `/theme new <name>` to create a self-contained `.toml` file cloned from the currently active theme (all 25 keys written uncommented), immediately register & activate it, and open it in your OS editor; `/theme edit [name]` to reopen an existing custom theme (or the active custom theme when `[name]` is omitted); and `/theme reload` to apply edits live:

      ```toml
      accent = "#cba6f7"
      border_active = "141"
      text = "reset"
      nick_palette = ["#f38ba8", "#a6e3a1", "#89b4fa", "#f9e2af"]
      ```

---

## 2. Screen Layout & Views

```text
  kerm-chat  workspace-name   # general   Topic or channel header      ↑ 12l · End

  FAVORITES                                ──── 2026-12-06 ────
▎ # general
  # dev                3      ▎ alice  14:10
                              ▎ Salut ! On déploie la **v0.1** ?
  CHANNELS
  # random                    ▎ bob  14:11
  # ops               @1      ▎ Carrément 🚀
                              ▎ `cargo test --workspace` est au vert.
  DIRECT MESSAGES             ▎ ↳ 2 rep
  ● alice                     ▎ [file: report.pdf]
  ○ charlie            1
                              · alice joined #general  (14:12)
                              bob is typing...
                              ┃ ❯ Message #general...
  ● alice · 🚀 Deep work      ↵ Send  Shift+↵ New line  Ctrl+K Jump  /? Help
```

### 2.1 Chrome & Focus Indicators

- **Aligned 4-band edge-to-edge tonal layout & focus indicators:** Surface-enabled themes separate regions through tonal elevation with zero wasted seam columns or horizontal `─`/`━` rules:
  1. **Aligned pane headers:** Adaptive height (`3` rows centered at `y + 1` when terminal height `>= 26`, `1` compact row on shorter terminals such as `80×24`), painted on distinct tonal levels from both adjacent headers and scrolling streams below (`surface_panel` sidebar brand header, `surface_input` main/tabbed/narrow-thread header, `surface_elevated` split thread header).
  2. **Content columns:** Sidebar (`surface_panel`) flush against Main (`surface_base`) flush against optional split Thread (`surface_panel`).
  3. **Composers:** Full-width `surface_input` band (omitting the divider row unless a post-length counter badge is active) with a single-focus rule: heavy accent `┃` on the focused composer, muted `▎` on unfocused composers.
  4. **Minimal 1-row bottom bar (`surface_base`):** Split at the sidebar/main boundary — compact bottom-left status (`● <user> · <status>`, prioritizing pending key chords, `mouse: off`, connection alerts, and update badges) aligned under the sidebar, and responsive bracketless context keycaps (`Tab`, `Esc`, `↵`) aligned under the main workspace.
- **Focus cues & transparent/`NO_COLOR` fallback:** Sidebar focus paints a left `┃` accent bar on the sidebar header; Messages and ThreadMessages focus highlights the header title in `accent` alongside `┃` on the selected message. Transparent (`surface_* = None`) and `NO_COLOR` modes fall back cleanly to the classic 5-row shell with `│`/`─`/`━` dividers, 2-row headers, and a full-width status strip above the help bar.
- **Channel header:** Truncates long topics with `…` and displays a right-aligned scroll badge (`↑ Nl · End` in `default`, `↑ Nl · G` in `vim`, or `↑ Nl` when `jump_bottom` is unbound) when scrolled up in history or detached from the live tail.
- **Loading & empty states:** Subtle Braille spinner (`⠋⠙⠹…`, or static `⋯` in reduced-motion mode) during workspace/channel loads (zero idle CPU wakeups), `OSC 9;4` native terminal progress bar (Windows Terminal, Ghostty, WezTerm, ConEmu, with `tmux` passthrough) during attachment uploads, downloads, and `/update` installs, action hint on empty channels, and a quiet top divider (`──── History limited by kSuite plan ────`) when `has_limitation == true`.
- **Modern terminal protocols:** Progressively enables the Kitty Keyboard Protocol (`Shift+Enter` newline disambiguation on supporting terminals, preserving `Alt+Enter` and `Ctrl+J` fallbacks), DEC Mode 2027 (Unicode Core) for accurate grapheme-cluster width rendering across emoji and combining marks, DEC Mode 2031 for automatic light/dark color-scheme reporting, and `OSC 11` / `OSC 111` native terminal background synchronization (aligning terminal outer padding with `surface_base` on supporting terminals and resetting in transparent/`NO_COLOR` mode), restoring all modes cleanly on suspend, exit, or panic.
- **Dynamic bracketless keycaps:** Help bar, modal footers, scroll badges, completion strips, inline banners, empty-state notices, and toasts resolve their bold bracketless keycaps (`Tab`, `Esc`, `↵`, custom overrides) dynamically from the active keymap and omit unbound actions cleanly.
- **Deactivated DM read-only guard:** 1-on-1 DMs with deactivated users (`delete_at > 0`) remain readable (including threads and `/commands`), while the channel and thread composers display a read-only indicator/placeholder and block outgoing messages, attachments, thread replies, and scheduled posts with a localized notice.
- **Public Channel Preview Mode:** Selecting an unjoined public channel from `/browse` opens it read-only (header `Preview` badge, read-only join banner replacing the composer, no read receipts or typing presence). Press `Enter` (or click the banner) to join and unlock messaging; press `Esc` to close preview and return to your previous joined channel.
- **Composer validation & broadcast confirmation:** Both main and thread composers enforce workspace `MaxPostSize` (loaded from `GET /api/v4/config/client?format=old`, default `16383`), showing a live character counter on the composer divider once within `500` chars of the limit (warning/exceeded states, hidden for `/` commands). Sending a message containing `@all`, `@channel`, or `@here` in a channel above the member threshold (`GET /api/v4/channels/:id/stats`) opens a confirmation modal showing the affected member count before posting.
- **Composer Markdown formatting & Live Preview:** Both main and thread composers support Markdown formatting shortcuts (`Ctrl+B` bold, `Ctrl+I` italic, `Ctrl+Alt+K` link with URL detection, `Ctrl+Alt+C` inline/fenced code, `Ctrl+Shift+X` strikethrough, `Alt+Shift+7/8/9` ordered list / unordered list / blockquote — all rebindable in `[chat.composer]`, wrapping/unwrapping selections or inserting paired markers at the cursor). Press `Ctrl+Alt+P` to toggle a docked **Live Markdown Preview** (`surface_elevated` panel with `▎` left accent bar, or thin top rule in transparent/`NO_COLOR` mode) directly above the active composer using the shared message-stream Markdown renderer, bounded to `1..=5` rows (`1..=3` on compact terminals like `80×24`) with latest-line windowing (`↑ +N` indicator) and `Esc` dismissal without clearing draft text (automatically reset on channel/workspace switch).

### 2.2 Sidebar

- **Pinned views:** Top-level `↳ Threads` (right-aligned unread/mention badge `@N` or `N`) and `✎ Drafts` (combined drafts + scheduled count badge when `> 0`), each showing an active `▎` bar when open, followed by a blank spacer.
- **Grouped sections & labels:** Collapsible `FAVORITES`, user-ordered custom categories, `CHANNELS`, `DIRECT MESSAGES`, and `MUTED` sections separated by 1 blank row. Channel prefixes use `#` (public), `🔒` (private), and `●`/`◐`/`○` (DM presence); Self-DMs append localized `(you)`/`(toi)` across sidebar, header, Quick Switcher, and DM picker; channels with an active draft show a subtle `✎` suffix. Sidebar keyboard navigation (`↑`/`↓`, `Alt+Up`/`Alt+Down`) and mouse wheel scrolling clamp cleanly at top and bottom boundaries instead of wrapping.
- **Progressive section pagination:** Expanded sections initially show up to `15` channels, always keeping unread/mentioned channels and the active channel visible even past the cap. When additional channels are hidden, a discreet `▾ Show more (+N)` row appears at the bottom of the section; pressing `Enter`, `Space`, or left-clicking reveals `+20` more channels and focuses the first newly revealed row. Collapsing a section or switching workspaces resets its limit to `15`, and the unread-only filter (`Ctrl+Shift+U`) bypasses pagination.
- **CRT unread badges & unread navigation:** Right-aligned badges reflect root-only channel activity (thread replies surface in the Threads view and never mark the parent channel unread). Press `Alt+Shift+Up`/`Alt+Shift+Down` to jump between unread channels, `Ctrl+Shift+U` to toggle the unread-only sidebar filter (keeping pinned views and the active channel anchored while displaying an active filter badge), or `Alt+Esc` to open a confirmation modal marking all unread channels and threads as read.
- **Server-backed categories & `UNREADS` section:**
  - Custom categories preserve server order, `channel_ids` ordering, and remain visible even when empty. Collapse state (`FAVORITES`, custom categories, `CHANNELS`, `DIRECT MESSAGES`) syncs directly with kChat (`ChannelCategory.collapsed` via `PUT .../categories/:id`, with optimistic UI update and rollback on error) and auto-expands on jump (`Ctrl+K`, `/join`, `g`).
  - **Favorites & `Move to…`:** Press `f` on any sidebar channel (or run `/fav [channel]`) to toggle Favorites; press `M` (or run `/category move <channel> <category>`) to open the `Move to…` picker modal and move a channel between eligible categories.
  - **Custom category CRUD & interactive Move/Reorder mode:** Press `c` to create a custom category (enforcing kSuite `sidebar_categories` quota with inline modal errors), `r` to rename, and `d`/`Delete` to delete (with confirmation noting channels relocate back to `Channels` / `Direct Messages`). Press `Shift+Up`/`Shift+Down` (`K`/`J` in `vim`) on any eligible server-backed category header or channel row to enter interactive **Move/Reorder mode** and step immediately — or choose `Move / Reorder` in the Sidebar Actions modal (`a`) to grab the row without stepping yet. While moving, the sidebar shows a `↕ Moving…` chip, highlights the grabbed row with a heavy left accent bar (`┃`) and `↕`, temporarily reveals collapsed destination categories during preview, guards against background channel refreshes, and switches the help bar to dynamic Move mode hints (`↑/↓ Move · ↵ Save · Esc Cancel`). Step with `↑`/`↓` (`k`/`j` in `vim`) or `Shift+Up`/`Shift+Down`, press `Enter` to commit in a single `PUT` (`PUT .../categories/order` or `PUT .../categories`, or zero calls if returned to its starting spot), or cancel cleanly with `Esc`, pane focus change, `FocusLost`, or mouse click (zero network calls). All category mutations are serialized FIFO per workspace with optimistic UI updates and rollback on error.
  - **Per-category sorting (`s` / `/category sort`):** Press `s` on any server-backed category header to open the sort mode picker (`Manual`, `Alphabetical`, `Recent Activity`), synced to kChat via `ChannelCategory.sorting`.
  - **Mark Category as Read (`R` / `/category read`):** Press `R` on any sidebar section header (`UNREADS`, `FAVORITES`, custom categories, `CHANNELS`, `DIRECT MESSAGES`, `MUTED`) to confirm and mark all unread channels in that section read in a single batch (`POST /api/v4/channels/members/me/mark_read`); shows a quiet info notice if the section has no unreads.
  - **Optional `UNREADS` section (`u` / `/unreads [on|off]`):** Toggles `sidebar_settings / show_unread_section` on kChat, lifting unread channels (and muted channels with mentions) into a top `UNREADS` section above `FAVORITES`, synchronized live across clients via Pusher preference events.
  - **Contextual sidebar help bar & Actions modal (`a`):** When the sidebar is focused, the bottom help bar adapts to the highlighted row type (channel/DM, custom category, standard category, virtual section, `Show more`, or pinned view) with dynamic favorite/mute labels and `a Actions` on actionable rows. Pressing `a` opens a centered Actions modal listing only the actions valid for the selected row alongside their live keybinding hints (keyboard `↑`/`↓`/`Home`/`End`/`Enter`/`Esc`, plus `j`/`k` in `vim`, and mouse click/wheel). On public/private channel rows this includes channel lifecycle actions (`Rename channel…`, `Edit channel header…`, `Edit channel purpose…`, `Convert to private/public…`, `Archive channel…`) targeting that selected channel, plus `Browse channels…` and `Create channel…` across channel, category, and section rows.
- **Muted channels & categories:**
  - Muted custom categories remain in place with a dimmed header + `🔇` indicator and muted child channels (`m` on the header toggles mute/unmute directly).
  - Individually muted channels outside muted custom categories group into the ephemeral `MUTED` section at the bottom (collapsed by default on startup), rendered dimmed with plain unread badges suppressed while preserving `@mention` alerts on both the collapsed header and expanded rows.
  - Set `hide_muted = true` under `[chat]` in `config.toml` to hide the `MUTED` section while keeping muted channels accessible via `Ctrl+K` and `/join`.
- **Draft persistence:** Drafts auto-save on channel switch, thread close, or channel root priority change (textless priority-only drafts are not saved), restore message text and channel root priority automatically on open, clear after a successful send or `Ctrl+U`/`Esc`, and never overwrite during post editing. Writes are serialized per draft, workspace drafts reload after pending writes finish, and failed server `DELETE`s restore the entry (preserving priority) in the Drafts view with an error badge & banner (without repopulating the composer) so you can retry with `d`.

### 2.3 Dedicated Views & Modals

All centered modals dim the underlying workspace with a backdrop scrim (alpha-blended toward black on RGB tonal themes, or `DIM` modifier preserving `Color::Reset` in transparent/`NO_COLOR` mode), render as frameless surface-elevated panels at full brightness with a left accent bar (`┃`)—falling back to thin rounded borders (`╭─╮`) in transparent or `NO_COLOR` mode—resolve their footer keycap hints dynamically from the active keymap (`default`, `vim`, or custom TOML), omit unbound actions, and degrade cleanly down to `80×24`.

- **Drafts & Scheduled (`Alt+d` / `/drafts [drafts|scheduled]` / `✎ Drafts`; actions configurable via `[chat.drafts]`):**
  - Full-height tabbed panel with `Drafts (N)` and `Scheduled (N)` tabs, compact 2-line rows (`IMPORTANT`/`URGENT` priority pills + subtle `✓` ack markers respecting `NO_COLOR`), and live Pusher refresh (`scheduled_post_*`).
  - **`Drafts` tab:** `Enter`/`o` opens the target channel or thread focusing its composer (restoring saved priority for channel root drafts), `d`/`Delete` deletes (or retries a failed delete), `←`/`→` switches tabs, `Esc` returns to the active channel.
  - **`Scheduled` tab:** Failed deliveries show an error badge and attachments show a `📎` count; `Enter`/`e` loads the message into its target composer to edit (restoring and allowing `Alt+m`/`/priority` edits on root scheduled posts while keeping priority disabled on thread replies; `Enter` updates via `PUT /api/v4/posts/schedule/{id}`, `Esc` cancels), `r` reschedules (preserving priority), `s` sends immediately (forwarding priority in `CreatePostRequest.metadata`) and removes the schedule entry, `d`/`Delete` cancels, and `o` jumps to the target channel/thread.
- **Schedule message modal (`Alt+Shift+S` / `Alt+s` in composer, or `r` to reschedule):**
  - Centered frameless elevated modal with local presets (`In 30 minutes`, `In 1 hour`, `Today at 18:00` when still future, `Tomorrow at 09:00`, `Next Monday at 09:00`) and a custom local date/time input (`Tab` to toggle; accepts `+30m`, `in 2h`, `HH:MM`, `tomorrow HH:MM`/`demain HH:MM`, `YYYY-MM-DD HH:MM` with inline validation).
  - HTTP `403` displays a localized plan/permission error without losing composer content.
- **Pinned posts (`P` / `/pin` on a non-ephemeral message, and `Alt+p` / `/pins` / `/pinned`):**
  - **Pin/Unpin (`P` / `/pin`):** Optimistically toggles pinned status in both the main channel and open thread streams (serialized per post with fenced failure rollback), displaying a subtle `Pinned` / `Épinglé` header badge (and grouped-post marker) respecting `NO_COLOR`.
  - **Pinned Posts modal (`Alt+p`, `/pins`, `/pinned`):** Centered frameless elevated modal listing the active channel's (or open thread's parent channel's) pinned posts newest-first with author, timestamp, subtle `↳` thread-reply cue, and 1-line preview. `Enter` (`g` in `default`, or click) jumps to the root post or thread reply, `g g`/`G` jump to top/bottom in `vim`, `P`/`d`/`Delete` unpins with rollback refresh on error, `Esc` (`q` in `vim`) closes, and live Pusher `post_edited`/`post_deleted`/reconnect events keep the list in sync.
- **Channel Info & Members modal (`Ctrl+Alt+I` / `Alt+i`, `/info`, `/members`, or Sidebar Actions `a`):**
  - Centered 3-tab modal (`Info` | `Members (N)` | `Files (N)`) with `Tab`/`Shift+Tab`, `←`/`→`, `Alt+1..3`, and mouse click switching, kept in sync with live Pusher membership and `channel_group_added` / `channel_group_removed` events.
  - **`Info` tab:** Displays channel topic/header, purpose, stats (members, guests, pinned posts, files), and interactive quick actions (`Favorite`, `Mute`, `Notifications`, `Copy Link`).
  - **`Members` tab:** Groups members into **CHANNEL ADMINS**, **TEAMS** (linked kChat groups), **MEMBERS**, and **PENDING INVITATIONS** (hidden from guests), with inline filtering (`/`), pagination (`60`/page with near-bottom auto-prefetch and `Load more`), Add Member user search (`a`/`+`), promote/demote channel admin (`r`), and inline-confirmed member removal or pending guest invite cancellation (`d`/`Delete`).
  - **`Files` tab:** Lazily loads channel files (`20`/page with near-bottom auto-prefetch and kSuite history limit footer) with `FileTypeFilter` chips (`Alt+←/→` or click: `All`, `Docs`, `Sheets`, `Slides`, `Code`, `Images`, `Audio`, `Video`). Press `Enter` (or click) to preview in-TUI, `Ctrl+O` to open externally, `s` to save to Downloads, or `Ctrl+G` to jump to the parent post.
- **Message reminders (`m` on a non-ephemeral message, and `/reminders`):**
  - **Reminder picker (`m`):** Centered frameless elevated modal with a 1-line post preview, 5 server presets (`In 30 minutes`, `In 1 hour`, `In 2 hours`, `Tomorrow`, `Next Monday`), and a custom local date/time input (`Tab` to toggle when enabled via `GET /api/v4/cloud/limits`; muted `[Paid plan]` badge when unavailable; HTTP `403`/`422` keeps the modal open with an inline error).
  - **Reminders modal (`/reminders`):** Lists active reminders sorted by due time with hydrated channel, author, and preview (or `[Message unavailable]` for deleted posts). `Enter`/`o` (or click) jumps to the target channel/thread post, `d`/`Delete` cancels, and `Esc` (`q` in `vim`) closes.
- **Forward message (`F` / `Shift+F` on a selected message in channel, thread, or public channel preview):**
  - Centered frameless elevated modal with a compact quoted preview card (author, `BOT` badge when applicable, timestamp, truncated body, source channel) and optional multi-line comment composer (`Shift+Enter`/`Alt+Enter`/`Ctrl+J` for newlines, live `MaxPostSize` length counter, `Enter` to forward, `Esc` to cancel).
  - **Public channel source:** Filterable destination picker (`↑`/`↓`/`Ctrl+P`/`Ctrl+N` or mouse click/wheel; `Tab`/`Shift+Tab` switches between destination picker and comment) listing active joined channels, active DMs/GMs, and workspace users to start a new 1:1 DM.
  - **Private channel source:** Displays a `⚠` privacy restriction banner and locks the destination to the same private channel (`Destination: 🔒 <channel>`), focusing the comment field immediately.
  - System, ephemeral, deleted, DM/GM, and archived private-channel posts show a localized info notice instead of opening the modal. Forwarding keeps you on the current channel and confirms with a toast (`Message forwarded to <target>.`).
- **Move thread (`W` on a selected message or thread reply in an active public/private channel):**
  - Centered frameless elevated modal with a subtle source context line (`From #channel · "preview…"`), filterable list of other active joined public (`#`) and private (`🔒`) channels (`↑`/`↓`/`Ctrl+P`/`Ctrl+N`/`PageUp`/`PageDown`/`Home`/`End`, mouse click/wheel, `Enter` to move, `Esc` to cancel), and inline error feedback for permission (`HTTP 403`) or disabled-feature (`HTTP 501`) responses.
  - Invoking `W` on any reply automatically resolves the thread root post. On success, closes the modal and matching RHS thread pane, removes the moved post from the source stream, reloads the active channel so the `WRANGLER` system notice appears immediately, refreshes sidebar counts (and the Threads view when active), and shows a confirmation toast (`Thread moved to <target>.`). System, ephemeral, deleted, DM/GM, archived-channel, and preview-mode posts show a localized info notice instead.
- **Post edit history (`E` on a selected edited message in the channel or thread stream):**
  - Centered frameless elevated modal with a responsive layout (2-column split on wide viewports `>= 96` cols; stacked compact list + scrollable preview on narrow terminals including `80×24`).
  - Lists revisions newest-first (`vN · Current`, `v1 · Original`) with timestamps (`↑`/`↓`/`Home`/`End`, plus `j`/`k` in `vim`, or mouse click/wheel to select; `PgUp`/`PgDn`, plus `Ctrl+U`/`Ctrl+D` in `vim`, or wheel over preview to scroll). Press `d` to toggle between **Diff** (line- and inline-level diff against the previous revision) and **Full** (rendered Markdown) views.
  - Press `r` or `Enter` on any non-current revision (outside preview mode and archived channels) for an inline confirmation prompt (`y`/`Enter` confirms, `n`/`Esc` cancels back to browsing). Restoring updates the live channel and open thread streams in place and shows a confirmation toast (`Message restored to version vN.`); `HTTP 403` permission errors stay inline in the modal. Unedited, system, ephemeral, and deleted posts show a localized info notice instead of opening the modal.
- **Quick modals:** Press `Ctrl+K` to open the Quick Switcher (searching joined channels, DMs, and debounced unjoined public channels with `Join` on selection), `Ctrl+Shift+K` (or `/msg`) to open the multi-select Direct / Group Message picker (`Tab` toggles up to 7 peers into chips, `Backspace` pops the last chip when the query is empty, live search matches both workspace users and existing group messages, and `Enter` opens a 1:1 DM / existing GM or creates a new GM), `Ctrl+/` / `F1` (or `?` outside composers, `/help`) to toggle the scrollable multi-section keybindings & commands help modal (`Global & Navigation`, `Sidebar`, `Messages`, `Composer`, `Threads & Drafts`, and `Slash Commands`, dynamically resolved from the active keymap), and `Alt+Esc` to confirm marking all unread channels and threads as read (shows a quiet banner when everything is already read).
- **Hide / Close DM & GM (`x`, Actions menu `a`, `/close`):** Hides a direct or group message from the sidebar via server-synced `direct_channel_show` / `group_channel_show` preferences (falling back cleanly to the next visible channel if active). Conversations automatically unhide when reopened or when a new message arrives.
- **Channel discovery & lifecycle modals (`/browse`, `/channel create`, `/channel convert`, `/rename`, `/header`, `/purpose`, `/archive`, `/unarchive`, `/privacy`):**
  - **Browse Channels (`/browse` / `/channels`):** Centered filterable directory with `All` / `Public` / `Private` / `Archived` tabs (`Tab`/`Shift+Tab` or `Alt+←/→`), `Hide joined` toggle (`Ctrl+H`), live debounced search, `Joined`/`Archived` badges, and mouse click/wheel support. Pressing `Enter` opens joined channels, enters read-only **Public Channel Preview Mode** for unjoined public channels, or restores archived channels (`POST /api/v4/channels/:id/restore`).
  - **Create Channel (`/channel create`):** Multi-field modal with `Public`/`Private` radio toggle (`Space`/`←`/`→`), Display Name with live auto-generated URL slug preview, optional Purpose and Header, inline validation, and kSuite quota/permission feedback.
  - **Convert GM to Private Channel (`/channel convert [name]` / Actions menu `a`):** Converts a group message into a private channel in the active workspace (`POST /api/v4/channels/:id/convert_to_channel?team_id=:teamId`, moving all members and history; blocked for guest accounts). Bare `/channel convert` or sidebar Actions opens a modal with display name input, live `🔒` URL slug preview, and quota/permission feedback; passing `[name]` converts directly.
  - **Edit Channel (`/rename`, `/header`, `/purpose`):** Bare commands open a prefilled single-field modal (empty header/purpose clears the field); passing an argument applies the update inline.
  - **Archive & Privacy Conversion (`/archive`, `/privacy`):** Centered confirmation modals (`y`/`Enter` confirms, `n`/`Esc` cancels; red error styling for archive, accent styling for bidirectional Public ↔ Private conversion with quota/permission feedback). Archiving removes the channel locally, closes any thread belonging to it, and falls back to the first remaining joined channel; `/unarchive [query]` opens Browse Channels directly on the `Archived` tab.
- **Threads view (`Ctrl+T` / `/threads [all|unread]` / `↳ Threads`):**
  - Full-height inbox with `All` and `Unread (N)` tabs, compact 2-line rows (author with `nick_palette`, `#channel`/`🔒`/`@user` label, timestamp, 1-line preview, `↳ N rep` + unread count), `before=<threadId>` infinite scroll pagination, and live Pusher updates.
  - **Responsive split:** On wide terminals (`>= 110` cols) splits `45%` list | `55%` thread detail pane (quiet placeholder until opened; never auto-opens on entry); on narrow terminals shows list or open thread full-width.
  - **Actions (configurable via `[chat.threads]`):** `Enter` (open in-place without switching channels), `o` (open in parent channel), `m` (toggle read/unread), `a` (mark all read), `f` (unfollow), `K` (copy link), `i` (focus composer), `←`/`→` (switch tabs), `Esc` (close thread back to list, or leave Threads view).

### 2.4 Message Stream & Media

- **Author grouping & badges:** `▎ <username>  HH:MM` headers with consistent per-author color, 5-minute grouping window (separating human posts from webhook/bot overrides sharing the same creator `user_id`), subtle ` BOT ` pill, ` IMPORTANT ` (`status_away`) / ` URGENT ` (`error`) priority pills, `Pinned` / `Épinglé` badge, `ℹ Info` / `ℹ Infos` badge on posts carrying `props.card` (also shown on grouped posts, respecting `NO_COLOR`), and muted `(edited)` tag. Selected messages use a thick accent `┃` bar.
- **Message priority, acknowledgements & persistent notifications:**
  - Press `Alt+m` (or run `/priority`) in the main channel composer to open the **Message Priority** picker (`Standard`, `Important`, `Urgent`, plus `Request acknowledgement` for Important/Urgent and `Persistent notifications` for Urgent). While elevated priority is active, a compact priority chip (`IMPORTANT` / `URGENT` + `✓ Ack` / `🔔 Persistent` + `Alt+m`) renders above the composer (and prefixes the pending attachments chip or scheduled-post edit banner when active). Priority persists on channel root drafts and scheduled posts (captured on `Alt+Shift+S`/`Alt+s` or `/schedule` and reset on confirmation, editable on root scheduled posts, preserved on reschedule, and forwarded on send-now), resets after sending or on `Ctrl+U`, and is preserved across `@all`/`@channel`/`@here` broadcast confirmation.
  - Posts requesting acknowledgement render an inline acknowledgement bar (`○ Acknowledge` / `○ Acknowledge (N)` for recipients, `✓ Acknowledged (N)` once confirmed, or `✓ N acknowledged` for authors). Press `a` on a selected post to acknowledge or undo within Mattermost's **5-minute undo window** (or open the detail modal on your own post), and `A` to open the **Acknowledgements** modal listing acknowledgers and timestamps with live Pusher updates (`post_acknowledgement_added` / `post_acknowledgement_removed`).
  - Incoming `persistent_notification_triggered` events for `Urgent` posts bypass the per-channel notification cooldown (while respecting global `NotifyMode::Off` and muted channels) to re-alert recipients via desktop/bell notifications.
- **Ephemeral posts:** Rendered inline with a muted dotted gutter (`┆`), localized ` SYSTEM ` / ` SYSTÈME ` pill (or bot/override author + ` BOT ` pill), italic `(Only visible to you)` tag, and full Markdown + `props.attachments` support. Dismiss locally with `d`; auto-cleared on channel switch, thread close, or `/clear`.
- **Markdown, code & wide blocks:** Rendered via `tui-markdown` with clean markerless headings, muted `─ <lang>` code headers (raw fences hidden), right-aligned muted line numbers on fenced code blocks (enabled by default; toggleable via `[chat] code_line_numbers` in `config.toml`), per-block clipboard copy (`Y` on a selected message copies a single fenced block directly or opens the item picker when 2+ blocks exist), pure-Rust `syntect` foreground-only syntax highlighting (adapting to dark/light themes and `NO_COLOR`), column-budget `table_width` cell wrapping, horizontal slicing for wide GFM tables & fenced code blocks (pinned left gutter + slim inline scrollbar `◂ ━━━━──── ▸`), clickable OSC 8 hyperlinks, compact `[label](url)` rendering (falling back to `label (url)` on unsupported terminals or `tmux`), and inline `@mention` (distinct broadcast `@all`/`@channel`/`@here` vs user mentions), `#hashtag`, and `~channel` highlighting (skipping code blocks, inline code, links, URLs, and `~~strikethrough~~`, with monochrome modifier fallbacks under `NO_COLOR`).
- **Cards, embeds, reactions & separators:**
  - Resolved Unicode emojis (`emojis`), grouped emoji reactions (`🚀 2`, highlighted when you reacted), muted system rows (`· <message>  (HH:MM)` — including localized `system_wrangler` move-thread notices across all 5 `TranslationID` variants with underlined clickable OSC 8 permalinks when present), subtle `↳ N rep` thread reply badge, and styled attachment placeholders (`[file: <name>]` / `[image: <name>]`).
  - Webhook/integration cards (`props.attachments` with colored accent bar, Markdown text, fields, footer, `🖼` image indicator).
  - **Forwarded email cards (`mail_attachment`):** Inline frameless accent-bar card (`✉ <subject>`, `From:`, `To:`, formatted timestamp) rendered above optional message text and file attachments, with `y` falling back to the email summary when the message body is empty.
  - **RHS info cards (`props.card`):** Posts carrying `props.card` display a subtle `ℹ Info` badge and surface `C Info` in the contextual help bar. Pressing `C` (in channel, thread, preview mode, or on ephemeral posts) opens a centered frameless Markdown modal with author title, post timestamp, vertical scrolling (`↑`/`↓`/`PgUp`/`PgDn`/`Home`/`End`, Vim `j`/`k`/`Ctrl+U`/`Ctrl+D`/`g g`/`G`, mouse wheel), horizontal panning (`←`/`→`/`Shift+←`/`→`, Vim `h`/`l`/`H`/`L`, `Shift+wheel`, bottom scrollbar), `y` to copy raw card Markdown, and `Esc`/`C` (`q` in `vim`, or outside click) to close.
  - **Voice messages (`custom_voice`):** Inline voice card showing `▶ Voice message`, duration (`M:SS`), and automatic transcript (`⋯ Transcribing…` while pending, updated live on `post_edited`). Transcripts longer than 300 chars collapse with `▸ Show more · Space` / `▾ Show less · Space` (`Space` expands/collapses in-place); press `o` to play in the OS default player, `s` to save the audio file, and `y` to copy the full transcript.
  - Compact 1-level internal kChat permalink quote cards (`metadata.embeds` `type == "permalink"` with `┃ ` accent bar, resolved author + `BOT` badge, 3-line capped summary or deleted notice, `#channel`/`🔒 channel` + timestamp footer).
  - Bold accented `──── New messages ────` separator above the first unread post (persists during visit; clears on send, channel switch, or `/clear`).
- **Multi-item picker & media gallery:** On a selected message, `o` (open file/link), `s` (save file), and `g` (jump to permalink) act in one keystroke for single items and open a centered item picker modal (keyboard + mouse) when 2+ items exist. Pressing `v` opens the in-TUI media preview modal with `←`/`→` (`h`/`l`) gallery navigation and `(i/N)` counter — supporting PNG, JPEG, animated GIF, and static/animated WebP images, `tui-markdown` rendering for Markdown files, and pure-Rust `syntect` syntax highlighting for code, config, text, and SVG-XML files (bounded to 64 KiB with a truncation notice in the subtitle and NUL-byte binary rejection, adapting to dark/light themes and `NO_COLOR`), with `y` to copy the previewed text content and horizontal panning (`←`/`→` on single items, `Shift+←`/`→`, `H`/`L`, horizontal wheel / `Shift+wheel`, and bottom scrollbar) for wide documents.

---

## 3. Slash Commands

Typed directly in either the main channel composer or the thread reply composer (with unified `/` autocomplete showing argument `hint` and `description` in a detail bar, `Tab`/`Shift+Tab` cycling, `→` ghost acceptance, and `Esc` dismissal; composers also provide inline `@mention` autocomplete with diacritic-normalized matching and debounced server user search, `~channel` autocomplete for joined channels ignoring `~~` strikethrough, and `:emoji:` autocomplete):

| Command | Behavior |
| --- | --- |
| `/join <channel>` | Switch to a joined channel by name (fuzzy/prefix match within current workspace), or fall through to the server `/join` command to join an unjoined public channel. |
| `/browse` | Alias `/channels`. Open the workspace channel browser modal (`All` / `Public` / `Private` / `Archived` filters, `Ctrl+H` hide joined, preview unjoined public channels, restore archived channels). |
| `/channel <create\|privacy\|archive\|unarchive\|convert>` | Open the Create Channel modal (`create`), confirm Public ↔ Private conversion (`privacy`), confirm archiving the active channel (`archive`), browse archived channels to restore one (`unarchive`), or convert the active group message into a private channel (`convert [name]`). |
| `/rename [name]` | Open the Rename Channel modal prefilled with the active channel's name, or rename it directly when `[name]` is provided (public/private channels only). |
| `/header [text]` | Open the Edit Channel Header modal, or update the active channel's header/topic directly when `[text]` is provided. |
| `/purpose [text]` | Open the Edit Channel Purpose modal, or update the active channel's purpose directly when `[text]` is provided. |
| `/archive` | Open the Archive Channel confirmation modal for the active public/private channel. |
| `/unarchive [query]` | Open Browse Channels directly on the `Archived` tab (optionally prefiltered with `[query]`) to restore an archived channel. |
| `/privacy` | Open the Public ↔ Private conversion confirmation modal for the active public/private channel. |
| `/info` | Open the Channel Info & Members modal (`Ctrl+Alt+I` / `Alt+i`) on the `Info` tab for the active channel. |
| `/members` | Open the Channel Info & Members modal directly on the grouped `Members` tab for the active channel. |
| `/msg [user] [text]` | Without arguments, open the interactive multi-select Direct / Group Message picker modal (`Tab` to toggle up to 7 peers, live user + GM search). With `<user>` (including your own username for a Self-DM), open an existing DM or create a new 1-on-1 DM (with disambiguation picker when multiple users match) and optionally send `[text]` immediately. |
| `/close` | Hide/close the active direct or group message from the sidebar (synced via `direct_channel_show` / `group_channel_show`; auto-unhides on reopen or new message). |
| `/meet [target\|web\|decline\|cancel]` | Start or join a kMeet conference in the active channel (or open thread's parent channel when run in a thread), in a 1-on-1 DM (`@user`), or directly by 10-digit code / `https://` URL. Suspends `kerm-chat` cleanly to hand the terminal to `kerm-meet` (passing the ephemeral JWT via `KERM_MEET_JWT`, `--from-chat`, `--subject`, and `--nick`), then restores the TUI and refreshes channels/messages on exit. Use `/meet web` (or automatic fallback when `kerm-meet` is not installed) to open the clean `https://` room URL (never containing `?jwt=`) in your browser; `/meet decline` and `/meet cancel` manage active channel calls. |
| `/me <action>` | Send an IRC-style action message (`_<action>_`) to the active channel or open thread. |
| `/mute [target]` | Mute the active channel (or open thread's channel when run in a thread), a named channel/DM, or a custom sidebar category. |
| `/unmute [target]` | Unmute the active channel (or open thread's channel when run in a thread), a named channel/DM, or a custom sidebar category. |
| `/fav [channel]` | Alias `/favorite`. Toggle Favorites status on the active channel (or open thread's parent channel) or a named channel/DM. |
| `/category <subcommand> ...` | Manage server-synced sidebar categories: `create <name>`, `rename <old> <new>` (supports quoted multi-word names), `delete <name>`, `move <channel> <category>`, `sort <category> <default\|manual\|alpha\|recent>`, and `read [category]` (marks all unread channels in a section as read). |
| `/unreads [on\|off]` | Toggle or explicitly set the optional top `UNREADS` sidebar section (`sidebar_settings / show_unread_section`). |
| `/search [query]` | Open the 4-tab Search modal (`Messages`, `Files`, `Mentions`, `Saved`) on `Messages` (immediately submits `[query]` when provided). Supports `Alt+1..4` / `Tab` tab switching, inline operator autocomplete (`from:`, `in:`/`channel:`, `on:`/`before:`/`after:`, `ext:` with `Tab` cycle & `Esc` dismiss), matched-term highlighting, and infinite auto-paginated scrolling (`20`/page). On the `Files` tab, filter by type with `Alt+←/→` (`All`, `Docs`, `Sheets`, `Slides`, `Code`, `Images`, `Audio`, `Video`), preview with `Enter`, open externally with `Ctrl+O`, or jump to the parent post with `Ctrl+G`. |
| `/mentions` | Open the Search modal on the `Mentions` tab (`Ctrl+Shift+M`), fetching paginated recent mentions via kChat OR-search (`mention_keys`, `@username`, `username`, and `first_name` when enabled) with matched-term highlighting and local client-side filtering. |
| `/saved` | Alias `/flagged`. Open the Search modal on the `Saved` tab with live client-side fuzzy filtering (`Ctrl+D` unsaves). |
| `/pin` | Pin or unpin the selected message in the active channel or open thread. |
| `/pins` | Alias `/pinned`. Open the channel Pinned Posts modal (`Alt+p`) to jump to (`Enter`, or `g` in `default`) or unpin (`P`/`d`/`Delete`) pinned messages. |
| `/reminders` | Open the active message reminders modal to jump to reminded posts (`Enter`/`o`) or cancel reminders (`d`/`Delete`). |
| `/threads [all\|unread]` | Open the dedicated Threads view (optionally selecting the `All` or `Unread` tab). |
| `/drafts [drafts\|scheduled]` | Open the dedicated Drafts & Scheduled view (optionally selecting the `Drafts` or `Scheduled` tab). |
| `/schedule [when] [message]` | Schedule a message in the active channel or open thread (e.g. `/schedule +30m Hello`, `/schedule tomorrow 09:00 Update`, `/schedule 2026-12-20 09:00 Launch`; or type a message and press `Alt+Shift+S` / `Alt+s` to open the time picker). |
| `/priority [standard\|important\|urgent] [ack] [persistent]` | Open the Message Priority picker (`Alt+m` in the main composer) or directly set priority and delivery flags (`ack` for Important/Urgent, `persistent` for Urgent) for the next channel root message. |
| `/attach <path\|clipboard>` | Alias `/upload`. Queue a local file or OS clipboard PNG image on the active channel or thread composer (drag & drop onto the terminal also attaches automatically). |
| `/ws [name]` | Open the workspace picker or switch directly to workspace `<name>`. The current workspace stays active while the target loads or refuses access. If the target fails to load, its name appears in the banner. Only a successful switch saves the new workspace to `config.toml`. |
| `/status [online\|away\|dnd\|offline\|:emoji: [text]\|custom <text>\|clear\|unset]` | Open the interactive status picker (with `x` to clear custom status), set presence, or set/clear a custom emoji + text status (text clamped to 100 chars; bare `/status custom` prints usage). Quick presence aliases `/online`, `/away`, `/dnd`, and `/offline` are also handled locally. |
| `/theme [name\|auto [on\|off]\|new <name>\|edit [name]\|reload]` | Open the live-preview scrollable theme picker (built-in + custom themes, `a` to toggle auto light/dark switching, revert on `Esc`), switch directly to `<name>` (persisted to `config.toml`; picking an opposite polarity disables `theme_auto`), toggle/set automatic Mode 2031 switching (`auto [on\|off]`), create & activate a self-contained custom `.toml` cloned from the active theme in your OS editor (`new <name>`), reopen an existing custom theme (`edit [name]`), or reload custom themes live (`reload`). |
| `/keymap [name\|new\|edit\|reload\|update]` | Open the scrollable keymap picker (`Enter` applies & saves to `config.toml`, `Esc` cancels), switch built-in/custom keymaps, scaffold a new custom keymap (`new <name>`), open a custom keymap in your OS editor (`edit [name]`), non-destructively add new actions/sections (`update [name]`), or reload `keymaps/*.toml` live (`reload`). |
| `/mouse [on\|off]` | Toggle or set terminal mouse capture (persisted as `[tui] mouse` in `config.toml`) to allow free native terminal text selection. |
| `/notify [off\|mentions\|all\|test\|channel [target]]` | Open the global notification settings modal (radio mode + checkboxes + backend diagnostics + `t` to test), set trigger mode directly, send a test notification, or open the per-channel notification preferences modal (`channel [target]`, also `n` on a sidebar channel). |
| `/update [daily\|weekly\|startup\|off]` | Check for updates and open the interactive update modal (scrollable release notes + SHA-256 verified self-update or package-manager upgrade hint), or set the passive background check cadence (persisted as `[ui] update_check`). After a self-update, a "What's New" modal is shown once on next launch. |
| `/clear` | Clear local scrollback view (does not delete server messages). |
| `/help` / `/?` / `/shortcuts` | Show dynamic multi-section keybindings and slash commands in a scrollable centered modal overlay. |
| `/logout` | Disconnect real-time session, remove stored API tokens (OS keyring and `<config_dir>/kerm/.env`), and return to the onboarding screen. |
| `/quit` / `/q` | Cleanly disconnect Pusher, restore terminal, and exit. |

Prefixing with `//` escapes slash-command parsing and sends a literal leading `/` message in both composers.

**Native & custom kChat server slash commands:**
- On workspace load, `kerm-chat` fetches workspace slash-command suggestions (`GET /api/v4/teams/{team_id}/commands/autocomplete_suggestions`) and merges them into `/` autocomplete below local commands in both the main and thread composers. Local `kerm-chat` commands (including `/mute`, `/search`, `/theme`, `/keymap`, `/mouse`) always take precedence on name/alias collisions.
- Any non-local `/command` (such as `/leave`, `/shrug`, or workspace custom commands) is executed against kChat via `POST /api/v4/commands/execute` (including `root_id` when invoked from a thread composer), followed by an immediate channel refresh. `/leave` is blocked inside reply threads with an error banner and executes via the server command from the main channel composer (automatically falling back to another channel afterward).
- Ephemeral responses (`response_type == "ephemeral"` or omitted, and real-time Pusher `ephemeral_message` events such as bot or integration feedback) render inline in the active channel or open thread with a muted `┆` gutter, `(Only visible to you)` header tag, and full Markdown + `props.attachments` card support; press `d` on a selected ephemeral post to dismiss it locally (ephemeral posts are also cleared on channel switch, thread close, or `/clear`, while surviving live channel/thread refreshes). Redirect (`goto_location`) and interactive-dialog (`trigger_id`, e.g. `/poll`) responses display informational notices without auto-opening URLs.
- Web-only UI commands (`/settings`, `/collapse`, `/expand`) are rejected locally with a notice; a bare `/` or a server HTTP `404` surfaces the standard unknown-command error.

---

## 4. Keybindings & Mouse

All keyboard presets (`default`, `vim`), named custom keymaps (`<config_dir>/kerm/keymaps/<name>.toml`), multi-key chords, and complete action tables for `kerm-chat` (`[common.*]` and `[chat.*]`, including `[chat.threads]` and `[chat.drafts]`) are documented in **[`docs/keybindings.md`](../../keybindings.md)**.

### `kerm-chat` Mouse & Pointer Interactions

| Context | Input | Action |
| --- | --- | --- |
| Sidebar | Left-click | Open `↳ Threads`, open `✎ Drafts`, collapse/expand a section header, expand `▾ Show more (+N)`, or open a channel/DM |
| Sidebar | Mouse wheel | Move sidebar selection up/down (clamps cleanly at top and bottom boundaries) |
| Threads / Drafts views | Left-click / Mouse wheel | Click tabs (`All`/`Unread` or `Drafts`/`Scheduled`) to switch, click a row to open/edit, or scroll the list |
| Messages / Thread | Left-click | Select message (auto-scrolls to keep selection visible); clicking `◂`, `▸`, or the track of an inline horizontal scrollbar pans that wide post |
| Messages / Thread | Mouse wheel | Scroll history line-by-line (3 lines per notch); horizontal wheel or `Shift+wheel` pans wide tables & code blocks under the cursor |
| Messages / Thread | `Shift+drag` / `Option+drag` | Bypass mouse capture in most terminals for native partial text selection (or run `/mouse off`) |
| Composer | Drag & Drop | Drop a local file onto the terminal to queue an attachment (`Esc` removes, `Enter` uploads & sends) |
| Modals | Outside click | Close or revert the active modal |

---

## 5. Configuration, Onboarding & Notifications

### 5.1 Onboarding & Credentials

- **Interactive onboarding:** Launching `kerm-chat` without a token (or with an invalid/expired token, or after `/logout`) opens a centered in-TUI setup view with:
  - Direct link to the token manager (`https://manager.infomaniak.com/v3/ng/profile/user/token/list`, scope `kchat`).
  - Masked token input with bracketed paste and live verification (`401` invalid/expired vs `403` missing scope vs network diagnostics).
  - 2-field form (`Tab` / `Shift+Tab` switches focus; `Enter` submits from either field) with a 3-option storage radio group (`↑`/`↓`/`Space`):
    1. **OS keyring (recommended)** — pre-selected by default (labeled **OS keyring (strict)** when `[auth] backend = "keyring"`).
    2. **`.env` file** (`<path>`).
    3. **Do not save (this session only)** — leaves `[auth]` untouched.
  - Persistent options save both the token and `[auth] backend` in `config.toml` on successful login.
- **Token resolution & shared config:** Shared `[ui]`, `[tui]`, and `[auth]` sections, `SecretStore` precedence, and `<config_dir>/kerm/config.toml` paths are documented in [`docs/architecture.md` §2](../../architecture.md#2-shared-configuration--token-resolution-kerm-core).

### 5.2 `[chat]` Config, CLI Flags & Environment Variables

- **`[chat]` section in `config.toml`:** Persists `workspace`, `hide_muted`, `code_line_numbers` (default `true`), and `[chat.notifications]` (`mode`, `desktop`, `bell`, `title_badge`, `preview`) across restarts while preserving other service sections.
- **CLI flags (`clap`):**
  - *Override & persist into `config.toml`:*
    - `--workspace <subdomain>`: Pre-select initial workspace.
    - `--theme <name|auto>`: Select one of the 14 built-in presets (7 dark/light paired families, default `kerm`) or a custom `.toml` theme from `<config_dir>/kerm/themes/` (pinning `theme_auto = false`), or pass `auto` to re-enable automatic Mode 2031 switching.
    - `--keymap <name>`: Select built-in preset (`default`, `vim`) or custom keymap stem from `keymaps/` (default `default`).
    - `--lang <en|fr>`: Override auto-detected OS UI language (defaults to OS locale via `sys-locale`, fallback `en`).
  - *Session-only (not persisted):*
    - `--logout`: Clear stored API tokens from the OS keyring and `<config_dir>/kerm/.env`, print a confirmation (noting if a shell env var is still set), and exit.
    - `--update`: Run a CLI update check & SHA-256-verified self-update (or print the package-manager upgrade hint) and exit.
    - `--log-file <path>`: Override debug log path (defaults to `<data_dir>/kerm-chat.log` in the OS local data directory).
    - `--log-level <level>`: `error` | `warn` | `info` | `debug` (default `info`).
- **Environment overrides:**
  - `NO_MOTION` / `REDUCED_MOTION`: Set any non-empty value (e.g. `1`) to enable reduced-motion accessibility mode (static `⋯` spinner, suppressed decorative ticks, static frame-0 GIF/WebP previews, steady non-blinking cursor) without modifying `[ui] reduced_motion` in `config.toml`.
  - `KERM_NO_UPDATE_CHECK`: Set any non-empty value (e.g. `1`) to suppress passive background update checks without modifying `config.toml`.
  - `KERM_GRAPHICS`: Override auto-detected image preview protocol (`kitty|sixel|halfblocks|off|none`).

### 5.3 Read Receipts & Notifications

- **Focus-aware read receipts:** Send `POST /api/v4/channels/members/me/view` when opening a channel or receiving a new message while the terminal window is focused and scrolled to the bottom (deduplicated per channel/latest post). Deferred on `FocusLost` and flushed immediately on `FocusGained`.
- **Hybrid notification delivery:** Auto-detected from environment — `OSC 99` (Kitty), `OSC 777` (Ghostty/WezTerm/VTE/foot), `OSC 9` (iTerm2/Warp/SSH), or native OS via `notify-rust` (Windows Terminal/Alacritty/Apple Terminal) — paired with optional terminal bell (`BEL`), Markdown-stripped previews, and a dynamic `(N) kerm-chat` `OSC 0` tab title badge (reset cleanly on exit or panic).
- **Filtering & cooldown:** Per-channel 3-second cooldown; automatically suppresses notifications for the currently viewed channel/thread while focused (other channels and unviewed views still notify), DND/OOO presence, muted channels, system/ephemeral notices, self-authored posts, and known unfollowed CRT threads (unless `@mentioned`).
- **Per-channel server preferences:** `/notify channel [target]` (or `n` on a sidebar channel) configures `mark_unread`, `desktop`, `desktop_threads`, `push`, `push_threads`, `ignore_channel_mentions`, and `channel_auto_follow_threads`; local filtering honors `desktop`, `desktop_threads`, `ignore_channel_mentions`, and `channel_auto_follow_threads`.
- **`tmux` support:** Enable `set -g focus-events on` and `set -g allow-passthrough on` for focus tracking, OSC notifications, and `OSC 9;4` progress.
