# kerm Roadmap

## Current Status

- **Suite Architecture:** **3-Layer Multi-TUI Platform (`kerm`)** complete (`crates/core/{kerm-core,kerm-tui}`, `crates/services/{kerm-chat-api,kerm-chat-rt}`, `crates/apps/kerm-chat`).
- **`kerm-chat` Phase:** **M4 — Post-MVP & Polish** (in progress).
- **Completed Foundations (M0–M3):**
  - **M0:** Rust Edition 2024 workspace, 7-day supply-chain cooldown, strict Clippy/deny gates, `en`/`fr` i18n with key-parity tests.
  - **M1 (`kerm-chat-api`):** Two-tier routing, redacted `BearerToken`, PHP/Laravel quirk deserializers, v0.1 + status + threads + files endpoints, wire fixture & HTTP tests.
  - **M2 (`kerm-chat-rt`):** Pusher v7 WebSocket client, `/broadcasting/auth`, heartbeats, exponential backoff, loopback tests.
  - **M3 (`kerm-chat` v0.1 MVP):** Frameless Charm TUI, onboarding + config persistence, multi-line composer, live Pusher sync + reconnect resync, read receipts, typing indicators, slash commands, `Ctrl+K` Quick Switcher, upward pagination (500-post buffer), and cross-platform mouse support.

---

## Completed in M4 & Suite Platform

- **Multi-TUI Workspace (`kerm`):** Trademark-free `kerm-*` naming across all crates, 3-layer workspace (`core` / `services` / `apps`), shared `kerm-core` (`BearerToken`, hierarchical `SecretStore` with `KERM_<SVC>_API_TOKEN` → `KERM_API_TOKEN`, sectioned `config.toml`, HTTP helpers) and `kerm-tui` (`Theme`, `TerminalSession`, VT100 render post-passes, `logging`, `i18n` helpers).
- **Themes & Accessibility:** Interactive `/theme` modal picker with live preview and `Esc` revert, `light` daylight preset, and `NO_COLOR` monochrome mode (`REVERSED` selection).
- **Presence & Status:** `/status` command & interactive modal picker (`online`, `away`, `dnd`, `offline`), custom status with emoji + text, and own presence dot/custom status preview in the status strip.
- **Cross-Platform Hardening & CI:** `Press | Repeat` key filtering, `Ctrl+J` universal newline fallback, `0o700`/`0o600` Unix permissions, and GitHub Actions CI matrix (Windows, macOS, Linux).
- **TUI Ergonomics & Layout Stability:** `60×16` minimum-size guard, fixed 1-line transient slot + anchored overlays, sidebar section spacers & right-aligned badges, priority-aware status strip, responsive help bar (`[/?]`), header topic truncation & scroll-position badge, Unicode-width dividers, and Braille loading spinner.
- **Composer UX — Command Registry, Autocomplete & History:** Single-source-of-truth `COMMAND_SPECS` registry, fuzzy subsequence autocomplete + dim inline ghost-text, prefix-filtered `↑`/`↓` history persisted per service, and interactive `/ws` modal picker.
- **Message Actions & Threads (Full CRT Support):** Selection, edit (`e`/`Ctrl+E`), delete confirmation (`d`), filterable emoji reaction picker (`r`), adaptive Thread panel (`>= 110` cols split / `< 110` cols dedicated), upward pagination, `UNREAD THREADS` sidebar section, and collapsible sidebar sections.
- **Rich Media (`kerm-chat`):** Attachment upload (drag & drop, `/attach`, clipboard paste), open/save attachments & links, OpenGraph embed cards, and in-TUI media preview (Halfblocks + Kitty/Sixel HD graphics + GIF animation).

---

## Next Milestones (Prioritized)

### 1. New Service TUI — `kerm-meet` *(Next)*
- **Phase 0:** Investigate & document video-conferencing / PIM Calendar endpoints (`docs/services/meet/api.md` & `ux.md`).
- **Phase 2 (`kerm-meet-api`):** Ad-hoc room URL builder/validator + authenticated calendar & scheduled conference endpoints on `kerm-core`.
- **Phase 3–4 (`kerm-meet`):** Dedicated Charm TUI (Quick Mode without token + Calendar sync, schedule/edit/delete conferences, open in browser/app, clipboard copy, optional `/meet` bridge in `kerm-chat`).

### 2. Suite-Wide & `kerm-chat` M4 Remaining
1. **OS Keychain Backend (`kerm-core`):** Implement `keyring` backend behind `[auth] backend = "auto" | "keyring" | "env"` for all `kerm` apps.
2. **Custom User Themes (`kerm-tui`):** Load user-defined `.toml` theme files from `<config_dir>/kerm/themes/` for all `kerm` apps.
3. **Global Search & Saved Posts (`kerm-chat`):** Workspace message search (`POST /api/v4/teams/:teamId/posts/search`) with jump-to-channel, plus flagged/saved posts.
4. **New DM & User Search (`kerm-chat`):** User-search and direct-channel creation endpoints so `/msg <user>` can open new DMs.
