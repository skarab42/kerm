# kirck Roadmap

## Current Status

- **Phase:** M3.1 Complete → Ready for M3.2
- **Done:** Documentation, M0 workspace + i18n, M1 `kchat-api`, M2 `kchat-realtime`, and M3.1 Charm TUI shell (onboarding, `config.toml` + `.env` persistence, `charm`/`tokyo`/`retro` themes, live read-only chat).
- **Next:** **M3.2 — Active Composer, Pusher Real-Time & Read Receipts** (live message sending, `kchat-realtime` WebSocket updates, `[● LIVE]` status indicator, deduplicated `view_channel` read receipts).

---

## M0 — Toolchain & Workspace Foundation *(Done)*

- Updated local Rust toolchain (`stable` 1.100.1, `nightly` 1.102.0) and pinned `rust-toolchain.toml` (`rustfmt`, `clippy`).
- Configured `.cargo/config.toml` (`global-min-publish-age = "7 days"`, `lint`, `lint-ci`, `format`, `format-ci` aliases), root `Cargo.toml`, `clippy.toml`, `rustfmt.toml`, `deny.toml`, `.gitignore`, `.gitattributes`, and `.editorconfig`.
- Bootstrapped `crates/kchat-api`, `crates/kchat-realtime`, and `crates/kirck` (including `rust-i18n` + `sys-locale` `en`/`fr` scaffolding with key-parity tests) with all verification gates green.

---

## M1 — `kchat-api` HTTP Client *(Done)*

- Two-tier host routing (`HostResolver`), redacted `BearerToken`, strict `Subdomain`/UUID/bounds validation, PHP/Laravel `serde` quirks (`empty_array_or_map`, `php_bool`, `has_limitation`, `optional_uuid`).
- Domain models (`Server`, `CurrentUser`, `User`, `UserStatus`, `Channel`, `ChannelMember`, `compute_channel_unread`, `Post`, `PostList`, `BroadcastAuth`) and `KchatClient` v0.1 endpoints + deterministic wire fixture tests.

---

## M2 — `kchat-realtime` Pusher v7 Client *(Done)*

- Implemented Pusher v7 framing (`protocol.rs`), channel builders (`private-team.*`, `presence-teamUser.*`, `presence-user.*`), event taxonomy (`event.rs`), exponential reconnect backoff (`backoff.rs`), and async `tokio-tungstenite` session loop (`session.rs`) with `/broadcasting/auth` and ping/pong heartbeats.
- Verified with deterministic protocol/event/backoff tests and all workspace gates green.

---

## M3 — `kirck` TUI v0.1 (Chat MVP) *(Next — Vertical Slices)*

Delivered in four live-testable vertical slices:

- **M3.1 — Shell TUI, Themes & Live Read-Only View *(Done)*:**
  - CLI (`clap`: `--workspace`, `--theme`, `--lang`, `--log-file`, `--log-level`), `tracing-appender` file logging, Charm onboarding screen with live auth diagnostics, and `<config_dir>/config.toml` + `.env` persistence (`directories`, `toml`, `dotenvy`).
  - Semantic `Theme` system (`charm`, `tokyo`, `retro` — zero hardcoded widget colors) and frameless Charm layout (pill header, author-grouped messages with `tui-markdown` + `emojis`, dismissible error toast, keycap help bar).
- **M3.2 — Active Composer, Pusher Real-Time & Read Receipts *(Next)*:**
  - `ratatui-textarea` composer (`Enter` sends via `POST /api/v4/posts`, `Alt`/`Shift+Enter` inserts newline).
  - Wire `kchat-realtime::run_session` for live incoming posts, channel/unread refreshes, presence updates, and `[WS: ●]` status indicator.
  - Deduplicated `view_channel` read receipts when at the bottom of the active channel.
- **M3.3 — IRC Slash Commands & Quick Switcher *(Planned)*:**
  - `/join`, `/msg`, `/me`, `/ws`, `/clear`, `/help` (localized overlay), `/quit`.
  - `Ctrl+K` quick channel/DM filter switcher.
- **M3.4 — v0.1 Polish *(Planned)*:**
  - Upward history pagination (`before` cursor), quiet `has_limitation` top notice, DM/resize/reconnect edge-case polish.

---

## M4 — Post-MVP & Polish *(Future / Backlog)*

Items intentionally deferred to keep v0.1 KISS:

- **Threads:** Dedicated thread panel or view, `get_post_thread`, `list_unread_threads`, `mark_thread_read`, replying in threads.
- **Message Actions:** Edit/delete own posts, emoji reactions (`add_reaction` / `remove_reaction`).
- **Discovery & Search:** Global message search (`POST /api/v4/teams/:teamId/posts/search`), saved/flagged posts.
- **Presence & Status:** Switch own status (`online` / `away` / `dnd`).
- **Credentials & Config:** Migrate token storage from `<config_dir>/.env` to OS keychain (`keyring`) — note: on macOS, ensure proper binary code-signing / Keychain ACL handling so users are not repeatedly prompted for their password.
- **Rich Media:** Open attachments/links in browser, optional terminal image protocol support (`ratatui-image`).
