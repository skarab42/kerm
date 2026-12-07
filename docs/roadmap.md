# kirck Roadmap

## Current Status

- **Phase:** **M4 — Post-MVP & Polish** (in progress)
- **Completed Foundations (M0–M3):**
  - **M0:** Rust Edition 2024 workspace (`kchat-api`, `kchat-realtime`, `kirck`), 7-day supply-chain cooldown, strict Clippy/deny gates, `en`/`fr` i18n with key-parity tests.
  - **M1 (`kchat-api`):** Two-tier Infomaniak routing, redacted `BearerToken`, PHP/Laravel quirk deserializers, v0.1 + status endpoints, wire fixture & HTTP tests.
  - **M2 (`kchat-realtime`):** Pusher v7 WebSocket client, `/broadcasting/auth`, heartbeats, exponential backoff, loopback tests.
  - **M3 (`kirck` v0.1 MVP):** Frameless Charm TUI, onboarding + config persistence, multi-line composer, live Pusher sync + reconnect resync, read receipts, typing indicators, slash commands, `Ctrl+K` Quick Switcher, upward pagination (500-post buffer), and cross-platform mouse support.

---

## M4 — Post-MVP & Polish

### Completed in M4

- **Themes & Accessibility:** Interactive `/theme` modal picker with live preview and `Esc` revert, `light` daylight preset, and `NO_COLOR` monochrome mode (`REVERSED` selection).
- **Presence & Status:** `/status` command & interactive modal picker (`online`, `away`, `dnd`, `offline`) backed by `GET`/`PUT /api/v4/users/me/status`, custom status with emoji + text (`/status :emoji: <text>`, `/status custom <text>`, `/status clear`, and `[x]` in the picker via `PUT`/`DELETE /api/v4/users/me/status/custom`), plus own presence dot and custom status preview in the status strip.
- **Cross-Platform Hardening & CI:** `Press | Repeat` key filtering, `Ctrl+J` universal newline fallback, `0o700` Unix config dir permissions, and GitHub Actions CI matrix (Windows, macOS, Linux).
- **TUI Ergonomics & Layout Stability:** `60×16` minimum-size guard, fixed 1-line transient slot + anchored overlays (zero message-stream jump), sidebar section spacers & right-aligned badges, priority-aware status strip, responsive help bar (`[/?]`), header topic truncation & scroll-position badge (`↑ Xl · [End]`), Unicode-width dividers, and Braille loading spinner.
- **Composer UX — Command Registry, Autocomplete & History:** Single-source-of-truth `COMMAND_SPECS` registry (parser, `/help`, and completions), fuzzy subsequence autocomplete + dim inline ghost-text (`→` / `Tab` accept, `Shift+Tab` reverse cycle, `Esc` dismiss without erasing input), prefix-filtered `↑`/`↓` history with disk persistence for slash commands (`<config_dir>/history`, `0600` on Unix), and interactive `/ws` modal picker.
- **Message Actions (Selection, Edit, Delete & Reactions):** Keyboard (`↑`/`↓`, `j`/`k`) and mouse message selection in `Messages`, full-page `PageUp`/`PageDown`, `(edited)` indicator + grouped emoji reaction display, in-composer edit mode (`e` on selected own post or `Ctrl+E` on latest own post via `PUT /api/v4/posts/:id/patch`), delete confirmation modal (`d` via `DELETE /api/v4/posts/:id`), and filterable emoji reaction picker (`r`, quick presets + instant `emojis` shortcode search, toggle `POST`/`DELETE` reactions with real-time Pusher sync).
- **Threads (Full CRT Support):** Adaptive Thread panel (`>= 110` cols split with dedicated reply composer, `< 110` cols dedicated view with `← #channel / Thread` breadcrumb), shared `MessageStreamState` enabling selection (`↑`/`↓`, mouse click) and `e`/`d`/`r` actions inside threads, `get_post_thread` with upward pagination (`perPage`/`fromPost`/`direction=up`), `mark_thread_read`, replying with `root_id`, live Pusher refresh, and an unread-only `UNREAD THREADS` sidebar section (`GET /api/v4/users/me/teams/:teamId/threads?extended=true&unread=true`).
- **Sidebar Folding & Scale:** Collapsible sidebar sections (`FAVORITES`, `CHANNELS`, `DIRECT MESSAGES`, `UNREAD THREADS`) with `▾`/`▸` chevrons, collapsed item count + unread/mention summary badges, keyboard (`Enter`/`Space`, `←`/`→`, `h`/`l`) and mouse toggle, auto-expand on jump (`Ctrl+K` / `/join`), and `config.toml` persistence.
- **Rich Media (Complete — Send, Open/Save, In-TUI HD Preview & Custom Emojis):** Local file upload (`POST /api/v4/files` + `file_ids` on `POST /api/v4/posts`), drag-and-drop path detection, `/attach <path | clipboard>` (alias `/upload`, with `clipboard` and filesystem path autocomplete), `Ctrl+V` OS-native clipboard PNG capture, fixed-slot attachment chip, styled OpenGraph link cards (`metadata.embeds`), authenticated file download (`GET /api/v4/files/:fileId`), `o` (open attachment/link) + `s` (save to Downloads), centered in-TUI media preview modal (`v`) with best-effort HD rendering (Sixel on Windows Terminal/Foot/xterm, Kitty Graphics on Kitty/Ghostty/WezTerm, automatic truecolor half-block fallback elsewhere; override via `KIRCK_GRAPHICS`) for PNG/JPEG, animated GIFs (`Action::Tick`), OpenGraph thumbnails (unauthenticated HTTPS), and scrollable Markdown/text files (`tui-markdown`), plus workspace custom & Infomaniak system emojis (`GET /api/v4/emoji`) searchable in `ReactionPicker`.

### Remaining in M4 (Prioritized Order)

1. **Global Search & Saved Posts *(Next)*:**
   - Workspace message search (`POST /api/v4/teams/:teamId/posts/search`) with jump-to-channel, plus flagged/saved posts.
2. **New DM & User Search *(API Investigation)*:**
   - Investigate kChat user-search and direct-channel creation endpoints so `/msg <user>` can open conversations with users who do not yet have an existing DM.
3. **Custom User Themes:**
   - Load user-defined `.toml` theme files from `<config_dir>/themes/`.
4. **OS Keychain Credentials:**
   - Migrate token storage from `<config_dir>/.env` to OS keychain (`keyring`), handling macOS code-signing / Keychain ACL UX cleanly.
