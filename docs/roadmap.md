# kirck Roadmap

## Current Status

- **Phase:** Pre-M0 (Framing & Documentation)
- **Done:** Project framing, standalone documentation (`README.md`, `AGENTS.md`, `docs/`), crate selection, and Infomaniak kChat API / Pusher v7 specification.
- **Next:** **M0 — Toolchain & Workspace Foundation** (update `rustup` to 1.100.1+ / latest nightly, bootstrap the 3-crate Cargo workspace with strict lints, `cargo-deny`, and 7-day publish-age cooldown).

---

## M0 — Toolchain & Workspace Foundation *(Next)*

- Update local Rust toolchain (`stable` >= 1.100.1, pinned `nightly` in `rust-toolchain.toml` for `rustfmt` nightly options) and verify `cargo-deny` availability.
- Configure `.cargo/config.toml` (`global-min-publish-age = "7 days"`, `lint`, `lint-ci`, `format`, `format-ci` aliases).
- Configure root `Cargo.toml` (workspace members, `edition = "2024"`, `resolver = "3"`, strict `[workspace.lints]`, release/dev profiles with `overflow-checks = true`).
- Add `clippy.toml`, `rustfmt.toml`, `deny.toml`, `.gitignore`, `.editorconfig`.
- Create minimal compiling skeletons for `crates/kchat-api`, `crates/kchat-realtime`, and `crates/kirck`.
- **Exit gate:** `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace`, and `cargo deny check` all pass cleanly.

---

## M1 — `kchat-api` HTTP Client *(Planned)*

- Implement two-tier host routing (`kchat.infomaniak.com` for server discovery, `<subdomain>.kchat.infomaniak.com` for workspace routes) with strict subdomain and UUID validation.
- Implement Bearer auth provider (redacted `Debug`, rejects CR/LF/NUL) and typed error enum (`thiserror`).
- Implement `serde` helpers for Infomaniak PHP/Laravel wire quirks (`[]` -> empty map, `0 | 1` -> `bool`, `has_limitation`).
- Implement v0.1 endpoints:
  - Reads: `list_servers`, `get_me`, `list_team_channels`, `list_channel_members`, `list_channel_categories`, `list_channel_posts` (pagination), `get_users_by_ids`, `get_user_statuses_by_ids`.
  - Writes: `create_post`, `view_channel`.
  - Realtime auth: `authorize_broadcasting_channel` (`POST /broadcasting/auth`).
- Compute per-channel unread and mention counts from channel + member snapshots.
- **Exit gate:** Deterministic unit tests covering all wire quirks, URL/input validation, and fixture deserialization.

---

## M2 — `kchat-realtime` Pusher v7 Client *(Planned)*

- Connect to `wss://websocket.kchat.infomaniak.com/app/kchat-key` via `tokio-tungstenite` (`rustls`).
- Handle Pusher v7 lifecycle: `pusher:connection_established` (`socket_id`), channel authorization via `kchat-api`, `pusher:subscribe` for `private-team.<teamId>`, `presence-teamUser.<teamUserId>`, `presence-user.<ikUserId>`.
- Implement heartbeat (`pusher:ping` / `pusher:pong`) and exponential backoff reconnection with jitter.
- Parse and emit typed domain events (`PostCreated`, `PostUpdated`, `PostDeleted`, `ChannelUpdated`, `StatusChanged`, `ConnectionState`).
- **Exit gate:** Deterministic protocol state-machine tests (handshake, auth failure, ping timeout, reconnect, event decoding) without requiring live network access.

---

## M3 — `kirck` TUI v0.1 (Chat MVP) *(Planned)*

- CLI (`clap`) & config loading (`IK_API_TOKEN` env var, log file via `tracing-appender`).
- TEA runtime loop (`State`, `Action`, `Effect`) wired to `tokio::sync::mpsc` channels for keyboard/terminal events, HTTP tasks, and Pusher events.
- Hybrid IRC + modern layout (`docs/ux-v0.1.md`):
  - Left sidebar: workspace header/switcher, Favorites / Channels / Direct Messages with unread & `@mention` badges and DM presence dots.
  - Main message stream: `[HH:MM] <nick>` header, Markdown rendered via `tui-markdown`, standard `:shortcode:` resolution via `emojis`, placeholders for attachments/custom emojis, subtle `[N rep]` badge for threads, pagination for older messages.
  - Status bar: connection state, active workspace/channel, help hint.
  - Bottom composer (`ratatui-textarea`): send messages and execute `/` commands (`/join`, `/msg`, `/me`, `/ws`, `/clear`, `/help`, `/quit`).
- Automatic `view_channel` read receipts when viewing the bottom of an active channel.
- **Exit gate:** Usable end-to-end against a live kChat workspace with an `IK_API_TOKEN`, plus unit tests for reducer/command parsing.

---

## M4 — Post-MVP & Polish *(Future / Backlog)*

Items intentionally deferred to keep v0.1 KISS:

- **Threads:** Dedicated thread panel or view, `get_post_thread`, `list_unread_threads`, `mark_thread_read`, replying in threads.
- **Message Actions:** Edit/delete own posts, emoji reactions (`add_reaction` / `remove_reaction`).
- **Discovery & Search:** Global message search (`POST /api/v4/teams/:teamId/posts/search`), saved/flagged posts.
- **Presence & Status:** Switch own status (`online` / `away` / `dnd`).
- **Credentials & Config:** Persistent config file (`toml` + `directories`) and OS keychain storage (`keyring`).
- **Rich Media:** Open attachments/links in browser, optional terminal image protocol support (`ratatui-image`).
