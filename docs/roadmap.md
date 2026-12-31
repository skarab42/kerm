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

2. **Wave P2 — Structural Parity & kSuite Ecosystem *(Active Focus — `#300`–`#317`)*:**
   - **Shipped in Wave P2:** Server-synced sidebar categories (CRUD, unified interactive Move/Reorder mode for categories and channels, `Move to…`, Favorites, sort modes, Mark Category as Read, and optional `UNREADS` section — [#38](https://github.com/skarab42/kerm/issues/38), [#241](https://github.com/skarab42/kerm/issues/241)); dynamic keymap-resolved modal footers ([#228](https://github.com/skarab42/kerm/issues/228)); full channel lifecycle (`/browse`, Public Channel Preview Mode, Quick Switcher unjoined public channels, `/channel create`, `/rename`, `/header`, `/purpose`, `/archive`, `/unarchive`, `/privacy` Public↔Private, and Sidebar Actions entries — [#212](https://github.com/skarab42/kerm/issues/212)); Group Messages (multi-select DM/GM picker up to 7 peers, GM search, hide/close DM/GM via `x`/`/close`/Actions with auto-unhide, and Convert GM to Private Channel via `/channel convert [name]`/Actions — [#214](https://github.com/skarab42/kerm/issues/214)); Advanced Search (infinite pagination, File Search + type filters, inline operator autocomplete & term highlighting, and Recent Mentions `Ctrl+Shift+M` / `/mentions` — [#215](https://github.com/skarab42/kerm/issues/215)); Channel Info & Members panel (`Ctrl+Alt+I` / `Alt+i`, `/info`, `/members` with `Info`, grouped `Members` + linked teams/pending guests/member management, and `Files` tabs — [#213](https://github.com/skarab42/kerm/issues/213)); Message Priority, Acknowledgements & Persistent Notifications (`Alt+m` / `/priority`, `IMPORTANT`/`URGENT` badges, `a`/`A` acknowledgements with 5-minute undo window, persistent urgent notifications, and priority persistence on channel drafts & scheduled posts — [#209](https://github.com/skarab42/kerm/issues/209), [#262](https://github.com/skarab42/kerm/issues/262)); Forward Post (`F` / `Shift+F` with channel/DM picker, optional multi-line comment, preview card, and private-channel restriction banner — [#294](https://github.com/skarab42/kerm/issues/294)); Move Thread (`W` with filterable public/private channel picker, `403`/`501` feedback, and localized `WRANGLER` system posts with OSC 8 permalinks — [#295](https://github.com/skarab42/kerm/issues/295)); Post Edit History & Restore (`E` with responsive Diff/Full preview, inline restore confirmation, `403` feedback, and live stream sync — [#296](https://github.com/skarab42/kerm/issues/296)); Composer Markdown formatting shortcuts & docked Live Markdown Preview (`Ctrl+Alt+P`, shared renderer, responsive height budget — [#297](https://github.com/skarab42/kerm/issues/297)); Code Block Line Numbers, Per-Block Copy (`Y`), `MAIL_ATTACHMENT` Email Cards & `props.card` RHS Info Cards (`C`) ([#298](https://github.com/skarab42/kerm/issues/298)); Inline Markdown Images, External Image Proxy (`GET /api/v4/image`), Per-Item `Space` Collapse/Expand & `/collapse`/`/expand` ([#299](https://github.com/skarab42/kerm/issues/299)).
   - **Realtime, Drafts, Reminders, CRT & Files ([#300](https://github.com/skarab42/kerm/issues/300)–[#304](https://github.com/skarab42/kerm/issues/304)):** Live `draft_*` sync & scheduled posts polish, reminder postpone buttons (`IkPostponeReminderButtons`), CRT & thread UX polish (`threadPresenceChannel`, enriched footer, Jump-to-new/recents, RHS toggle), reactions & emoji picker polish (`+:`/`-:`, mouse pills, recents/skin tone), and upload progress / edit attachments / ZIP download / public links.
   - **Navigation, Multi-Workspace & Channel Guards ([#305](https://github.com/skarab42/kerm/issues/305)–[#307](https://github.com/skarab42/kerm/issues/307)):** Multi-workspace live sync (`badge_updated`, `team_status_changed`, `ksuite_*`, `Ctrl+Alt+[1-9]`), resizable LHS/RHS panes & sidebar polish, and Infomaniak leave/removal guards.
   - **Presence, Notifications, Groups & kSuite Ecosystem ([#308](https://github.com/skarab42/kerm/issues/308)–[#317](https://github.com/skarab42/kerm/issues/317)):** Auto-idle presence (`client-user_update_active_status`), timed DND / OOO / custom status picker, scheduled absences display, user profile popover & DM local time, `@group` autocomplete/management & private-channel mention warnings, Guest badges/banners/restrictions, server-synced `user.notify_props` & `mention_keys`/`highlight_keys`, OS DND detection, kSuite plan quotas (`GET /usage`, `quota_changed`, `409 quota-exceeded`), and **Euria AI** (rewrite/streaming + summarize/translate).

3. **Wave P3 — Long-Term Parity Backlog (`#147`, `#186`, `#216`, `#318`–`#329`):**
   - Deferred while aligning all of `kerm-chat`: real-time kMeet call lifecycle ([#216](https://github.com/skarab42/kerm/issues/216)), embedded native `kerm-meet` call pane ([#147](https://github.com/skarab42/kerm/issues/147)), Polls & Interactive Dialogs ([#186](https://github.com/skarab42/kerm/issues/186)), kDrive ([#318](https://github.com/skarab42/kerm/issues/318)), outbound voice recording & in-TUI playback ([#319](https://github.com/skarab42/kerm/issues/319)), Smart Paste & `Ctrl+Enter` modes ([#320](https://github.com/skarab42/kerm/issues/320)), LaTeX ([#321](https://github.com/skarab42/kerm/issues/321)), Giphy ([#322](https://github.com/skarab42/kerm/issues/322)), rich media/YouTube ([#323](https://github.com/skarab42/kerm/issues/323)), display/density preferences ([#324](https://github.com/skarab42/kerm/issues/324)), cross-team search & additional locales ([#325](https://github.com/skarab42/kerm/issues/325)), Teams & CPA ([#326](https://github.com/skarab42/kerm/issues/326)), security/audit ([#327](https://github.com/skarab42/kerm/issues/327)), Insights & Backstage ([#328](https://github.com/skarab42/kerm/issues/328)), and Desktop/OS capabilities & diagnostics ([#329](https://github.com/skarab42/kerm/issues/329)).

### `kerm-meet`

Lots 0–5 are complete (signaling, Opus voice, bidirectional VP8 video, device pickers, and authenticated handoff). Further `kerm-meet` enhancements and `kerm-chat` call integrations ([#146](https://github.com/skarab42/kerm/issues/146), [#147](https://github.com/skarab42/kerm/issues/147), [#216](https://github.com/skarab42/kerm/issues/216), [#35](https://github.com/skarab42/kerm/issues/35), [#278](https://github.com/skarab42/kerm/issues/278)–[#280](https://github.com/skarab42/kerm/issues/280)) are queued in Wave P3 while full `kerm-chat` parity takes priority.

---

## Browsing the Backlog (GitHub Issues)

Use these live filters to find active work:

- **Wave P1 ready to pick up:** [`priority:p1` + `status:ready`](https://github.com/skarab42/kerm/issues?q=is%3Aissue+is%3Aopen+label%3Apriority%3Ap1+label%3Astatus%3Aready) (all [`priority:p1`](https://github.com/skarab42/kerm/issues?q=is%3Aissue+is%3Aopen+label%3Apriority%3Ap1))
- **Wave P2 active backlog:** [`priority:p2`](https://github.com/skarab42/kerm/issues?q=is%3Aissue+is%3Aopen+label%3Apriority%3Ap2)
- **Wave P3 long-term backlog:** [`priority:p3`](https://github.com/skarab42/kerm/issues?q=is%3Aissue+is%3Aopen+label%3Apriority%3Ap3)
- **Great starting points:** [`good first issue`](https://github.com/skarab42/kerm/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22)
- **Currently in progress:** [`status:in-progress`](https://github.com/skarab42/kerm/issues?q=is%3Aissue+is%3Aopen+label%3Astatus%3Ain-progress)
- **External triage queue:** [`status:triage`](https://github.com/skarab42/kerm/issues?q=is%3Aissue+is%3Aopen+label%3Astatus%3Atriage)
