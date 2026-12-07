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
- **Presence & Status:** `/status` command & interactive modal picker (`online`, `away`, `dnd`, `offline`) backed by `GET`/`PUT /api/v4/users/me/status`, plus own presence dot in the status strip.
- **Cross-Platform Hardening & CI:** `Press | Repeat` key filtering, `Ctrl+J` universal newline fallback, `0o700` Unix config dir permissions, and GitHub Actions CI matrix (Windows, macOS, Linux).
- **TUI Ergonomics & Layout Stability:** `60×16` minimum-size guard, fixed 1-line transient slot + anchored overlays (zero message-stream jump), sidebar section spacers & right-aligned badges, priority-aware status strip, responsive help bar (`[/?]`), header topic truncation & scroll-position badge (`↑ Xl · [End]`), Unicode-width dividers, and Braille loading spinner.

### Remaining in M4 (Prioritized Order)

1. **Composer UX — Command Registry, Autocomplete & History *(Next)*:**
   - Single-source-of-truth command registry (names, aliases, usage, inline vs modal dispatch, help metadata) so future commands require zero cross-file duplication.
   - Modern shell-style inline ghost-text completion + fuzzy `Tab` / `↑`/`↓` candidate selection for commands and arguments.
   - Improved composer history (prefix-filtered `↑`/`↓` recall, deduplication, and explicit decision on optional disk persistence).
2. **Message Actions:**
   - Message selection in the `Messages` pane (keyboard + mouse) as the shared foundation for both actions and threads.
   - Edit/delete own posts (`PUT`/`DELETE /api/v4/posts/:postId`) and emoji reactions (`POST`/`DELETE` reactions).
3. **Threads:**
   - Dedicated thread side panel (or narrow-terminal view), `get_post_thread`, `list_unread_threads`, `mark_thread_read`, and replying with `root_id`.
4. **Custom Status:**
   - Extend `/status` with custom text + emoji (`PUT`/`DELETE /api/v4/users/me/status/custom`).
5. **Global Search & Saved Posts:**
   - Workspace message search (`POST /api/v4/teams/:teamId/posts/search`) with jump-to-channel, plus flagged/saved posts.
6. **New DM & User Search *(API Investigation)*:**
   - Investigate kChat user-search and direct-channel creation endpoints so `/msg <user>` can open conversations with users who do not yet have an existing DM.
7. **Custom User Themes:**
   - Load user-defined `.toml` theme files from `<config_dir>/themes/`.
8. **OS Keychain Credentials:**
   - Migrate token storage from `<config_dir>/.env` to OS keychain (`keyring`), handling macOS code-signing / Keychain ACL UX cleanly.
9. **Rich Media:**
   - Open attachments/links in the system browser and optional terminal image rendering (`ratatui-image`).
