# kerm Suite Roadmap

High-level status, active parity direction, and issue-tracker navigation across the `kerm` suite.

> **Single source of truth for the backlog:** All planned work, bugs, and quick wins live in **[GitHub Issues](https://github.com/skarab42/kerm/issues)** using orthogonal labels (`area:*`, `priority:*`, `status:*`, `good first issue`). This document stays intentionally high-level so it never drifts from the tracker.

---

## Suite Overview

| Module | Code | Stage | Summary | Spec / Parity | Backlog |
| --- | :---: | --- | --- | --- | --- |
| **`kerm-chat`** | `KRM-01` | M4 — Post-MVP & Polish | Team-chat TUI over Pusher v7 with threads, drafts, scheduled posts, reminders, media preview, themes, keymaps, and `/meet` bridge. | [UX](services/chat/ux.md) · [API](services/chat/api.md) · [Parity](services/chat/kchat-parity.md) | [`area:chat`](https://github.com/skarab42/kerm/issues?q=is%3Aissue+is%3Aopen+label%3Aarea%3Achat) |
| **`kerm-meet`** | `KRM-02` | Lots 0–5 Complete | Pure-Rust XMPP/MUC/Jingle & `str0m` WebRTC conferencing TUI with Opus voice, VP8 video, device pickers, and JWT handoff. | [Protocol](services/meet/protocol.md) | [`area:meet`](https://github.com/skarab42/kerm/issues?q=is%3Aissue+is%3Aopen+label%3Aarea%3Ameet) |
| **Shared Platform** | — | Active | 4-layer Rust 2024 workspace (`kerm-core`, `kerm-app`, `kerm-tui`, `kerm-chat-core`), OS keyring, self-updater, themes, keymaps, `en`/`fr` i18n. | [Architecture](architecture.md) · [Headless Core](services/chat/headless-core.md) | [`area:platform`](https://github.com/skarab42/kerm/issues?q=is%3Aissue+is%3Aopen+label%3Aarea%3Aplatform) |
| **Packaging & CI** | — | Active | Multi-OS GitHub Actions matrix, Nix flake, `prek` + DRY gates (`cargo-dry4rust`/`jscpd`), `release-plz` + `cargo-dist` releases. | [CONTRIBUTING.md](../CONTRIBUTING.md) | [`area:infra`](https://github.com/skarab42/kerm/issues?q=is%3Aissue+is%3Aopen+label%3Aarea%3Ainfra) |

*Future suite slots (`KRM-03`..`KRM-09`: `kerm-mail`, `kerm-drive`, `kerm-cal`, `kerm-contacts`, `kerm-paste`, `kerm-transfer`, `kerm-euria`) are reserved in [`docs/brand.md`](brand.md) and will open once core chat & meet parity milestones stabilize.*

---

## Active Direction

### `kerm-chat` Parity Waves

Full feature-by-feature tracking against official kChat lives in **[`docs/services/chat/kchat-parity.md`](services/chat/kchat-parity.md)**. Remaining gaps are organized into three prioritized waves:

1. **Wave P1 — Core Parity *(Quick Wins & Foundation — Complete)*:**
   - All Wave P1 items shipped (composer validation & enriched autocomplete, pin/unpin & Pinned Posts modal, voice message transcription/playback & `client-user_recording`, syntax-highlighted code/text/WebP media preview, and core keyboard shortcuts).

2. **Wave P2 — Structural Parity & kSuite Ecosystem *(Next Focus)*:**
   - **Shipped in Wave P2:** Server-synced sidebar categories (CRUD, unified interactive Move/Reorder mode for categories and channels, `Move to…`, Favorites, sort modes, Mark Category as Read, and optional `UNREADS` section — [#38](https://github.com/skarab42/kerm/issues/38), [#241](https://github.com/skarab42/kerm/issues/241)); dynamic keymap-resolved modal footers ([#228](https://github.com/skarab42/kerm/issues/228)); full channel lifecycle (`/browse`, Public Channel Preview Mode, Quick Switcher unjoined public channels, `/channel create`, `/rename`, `/header`, `/purpose`, `/archive`, `/unarchive`, `/privacy` Public↔Private, and Sidebar Actions entries — [#212](https://github.com/skarab42/kerm/issues/212)); Group Messages (multi-select DM/GM picker up to 7 peers, GM search, hide/close DM/GM via `x`/`/close`/Actions with auto-unhide, and Convert GM to Private Channel via `/channel convert [name]`/Actions — [#214](https://github.com/skarab42/kerm/issues/214)); Advanced Search (infinite pagination, File Search + type filters, inline operator autocomplete & term highlighting, and Recent Mentions `Ctrl+Shift+M` / `/mentions` — [#215](https://github.com/skarab42/kerm/issues/215)); Channel Info & Members panel (`Ctrl+Alt+I` / `Alt+i`, `/info`, `/members` with `Info`, grouped `Members` + linked teams/pending guests/member management, and `Files` tabs — [#213](https://github.com/skarab42/kerm/issues/213)); Message Priority, Acknowledgements & Persistent Notifications (`Alt+m` / `/priority`, `IMPORTANT`/`URGENT` badges, `a`/`A` acknowledgements with 5-minute undo window, persistent urgent notifications, and priority persistence on channel drafts & scheduled posts — [#209](https://github.com/skarab42/kerm/issues/209), [#262](https://github.com/skarab42/kerm/issues/262)).
   - **Structural Chat Workflows ([#216](https://github.com/skarab42/kerm/issues/216)):** Real-time kMeet call lifecycle (`conference_*` events, incoming/active banners, `POST_TYPES.CALL` card, large-channel confirm).
   - **Power-User Polish & Ecosystem:** Multi-workspace live badges, `threadPresenceChannel`, external image proxy, complementary auto-idle presence (`client-user_update_active_status`), composer Markdown shortcuts & live preview, code block line numbers & per-block copy, Forward/Move/Edit History, reminder postpone buttons, drafts/scheduled/reaction/CRT polish, special kChat post cards (`MAIL_ATTACHMENT`, `props.card`), Infomaniak leave guards, resizable panes, `@group` & Guest badges, user profile popover, timed DND & scheduled absences, server-synced `user.notify_props` & OS DND detection, **Euria AI** (rewrite, summarize, translate), and kSuite quota feedback (`409 quota-exceeded`).

3. **Wave P3 — Long-Term Parity Backlog:**
   - Embedded native `kerm-meet` call pane ([#147](https://github.com/skarab42/kerm/issues/147)), Polls & Interactive Dialogs ([#186](https://github.com/skarab42/kerm/issues/186)), kDrive upload/download, display/locale preferences, and deferred parity items (LaTeX, Giphy, Teams management, and rich OS/ecosystem capabilities).

### `kerm-meet`

Lots 0–5 are complete (signaling, Opus voice, bidirectional VP8 video, device pickers, and authenticated handoff). Active work focuses on call reliability polish, real-time call lifecycle integration with `kerm-chat` ([#216](https://github.com/skarab42/kerm/issues/216)), and the future embedded native call pane ([#147](https://github.com/skarab42/kerm/issues/147)).

---

## Browsing the Backlog (GitHub Issues)

Use these live filters to find active work:

- **Wave P1 ready to pick up:** [`priority:p1` + `status:ready`](https://github.com/skarab42/kerm/issues?q=is%3Aissue+is%3Aopen+label%3Apriority%3Ap1+label%3Astatus%3Aready) (all [`priority:p1`](https://github.com/skarab42/kerm/issues?q=is%3Aissue+is%3Aopen+label%3Apriority%3Ap1))
- **Wave P2 queued:** [`priority:p2`](https://github.com/skarab42/kerm/issues?q=is%3Aissue+is%3Aopen+label%3Apriority%3Ap2)
- **Great starting points:** [`good first issue`](https://github.com/skarab42/kerm/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22)
- **Currently in progress:** [`status:in-progress`](https://github.com/skarab42/kerm/issues?q=is%3Aissue+is%3Aopen+label%3Astatus%3Ain-progress)
- **External triage queue:** [`status:triage`](https://github.com/skarab42/kerm/issues?q=is%3Aissue+is%3Aopen+label%3Astatus%3Atriage)
