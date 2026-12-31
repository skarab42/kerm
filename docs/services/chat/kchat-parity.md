# Infomaniak kChat Feature Reference & `kerm-chat` Parity Matrix

Single source of truth combining the complete feature catalog of official Infomaniak kChat clients (`webapp-kChat` and `desktop-kChat`) with `kerm-chat`'s verified parity status (post-PR #202).

- Features tagged **`[kChat]`** are Infomaniak-specific additions or divergences from upstream Mattermost.
- Protocol wire quirks, deserialization rules, and `kerm-chat` HTTP/WS contracts live in [`api.md`](api.md).
- Active implementation work is tracked in [GitHub Issues](https://github.com/skarab42/kerm/issues).

---

## Parity Legend & Wave Summary

| Badge | Meaning |
| :-: | --- |
| ✅ Shipped | Implemented and verified in `kerm-chat` / `kerm-chat-core` |
| 🟡 Partial | Core workflow shipped; remaining gaps noted with target wave |
| ⏳ P1 | **Wave P1 — Core Parity (Quick Wins & Foundation):** High-impact daily workflows and transport resilience |
| 📋 P2 | **Wave P2 — Structural Parity & kSuite Ecosystem:** Major chat workflows (categories, channel lifecycle, GM, search, priority/ack, live calls), power-user polish, absences, Euria AI, quotas |
| 📋 P3 | **Wave P3 — Long-Term Parity Backlog:** Deferred — not prioritized for the current TUI milestone |
| ⚪ N/A | Unused legacy in official `webapp-kChat`, or intentional TUI-specific divergence |

| Wave | Focus & Highlights | Tracked Issues |
| --- | --- | --- |
| **P1 — Core Parity (Quick Wins & Foundation)** | ✅ Complete *(Composer validation, `~channel` & enriched `/`/`@` autocomplete, and `@`/`#`/`~` Markdown highlighting shipped in [#206](https://github.com/skarab42/kerm/issues/206); pin/unpin `P` & channel Pinned Posts modal `/pins` / `Alt+p` shipped in [#207](https://github.com/skarab42/kerm/issues/207); voice message transcription/playback & inbound `client-user_recording` shipped in [#210](https://github.com/skarab42/kerm/issues/210); `syntect` code/text/SVG-XML preview + copy (`y`) + WebP support shipped in [#211](https://github.com/skarab42/kerm/issues/211); core keyboard shortcuts `Ctrl+/`, `Alt+Shift+Up/Down`, `Ctrl+Shift+K`, `Ctrl+Shift+U`, and `Alt+Esc` shipped in [#217](https://github.com/skarab42/kerm/issues/217).)* | — |
| **P2 — Structural Parity & kSuite Ecosystem** | Live `draft_*` sync & scheduled posts polish, reminder postpone buttons, CRT & thread UX polish (`threadPresenceChannel`), reactions & emoji picker polish, upload progress / ZIP / public links, multi-workspace live badges, resizable panes & sidebar polish, Infomaniak leave guards, auto-idle presence (`client-user_update_active_status`), timed DND / OOO / custom status picker, scheduled absences, user profile popover & DM local time, `@group` & Guests, server-synced `user.notify_props` & OS DND detection, kSuite quota feedback, and Euria AI (rewrite/streaming/summarize/translate). *(Server-synced sidebar categories, sort modes, Favorites, `Move to…`, Mark Category as Read, and `UNREADS` section shipped in [#38](https://github.com/skarab42/kerm/issues/38); full channel lifecycle — `/browse`, Public Channel Preview Mode, Quick Switcher unjoined public channels, `/channel create`, `/rename`, `/header`, `/purpose`, `/archive`, `/unarchive`, and `/privacy` Public↔Private — shipped in [#212](https://github.com/skarab42/kerm/issues/212); Group Messages (GM) — multi-select DM/GM picker, GM search, hide/close DM/GM, and Convert GM to Private Channel — shipped in [#214](https://github.com/skarab42/kerm/issues/214); Advanced Search — infinite pagination, File Search + type filters, operator autocomplete & term highlighting, and Recent Mentions `Ctrl+Shift+M` — shipped in [#215](https://github.com/skarab42/kerm/issues/215); Channel Info & Members panel (`Ctrl+Alt+I` / `/info` / `/members` with `Info`, grouped `Members`, and `Files` tabs) — shipped in [#213](https://github.com/skarab42/kerm/issues/213); Message Priority (`Important`/`Urgent`), Acknowledgements (`a`/`A`), Persistent Notifications (`Alt+m` / `/priority`), and priority persistence on channel drafts & scheduled posts — shipped in [#209](https://github.com/skarab42/kerm/issues/209) & [#262](https://github.com/skarab42/kerm/issues/262); Forward Post (`Shift+F` with channel/DM picker, optional comment, preview card, and private-channel restriction banner) — shipped in [#294](https://github.com/skarab42/kerm/issues/294); Move Thread (`W`) & localized `WRANGLER` system posts — shipped in [#295](https://github.com/skarab42/kerm/issues/295); Post Edit History (`E`) with Diff/Full preview & one-click version restore — shipped in [#296](https://github.com/skarab42/kerm/issues/296); Composer Markdown formatting shortcuts & docked Live Markdown Preview (`Ctrl+Alt+P`) — shipped in [#297](https://github.com/skarab42/kerm/issues/297); fenced code block line numbers, per-block copy (`Y`), `MAIL_ATTACHMENT` email cards & `props.card` RHS info cards (`C`) — shipped in [#298](https://github.com/skarab42/kerm/issues/298); inline Markdown images, external image proxy (`GET /api/v4/image`), per-image/embed `Space` collapse/expand, and `/collapse` & `/expand` — shipped in [#299](https://github.com/skarab42/kerm/issues/299).)* | [#300](https://github.com/skarab42/kerm/issues/300)–[#317](https://github.com/skarab42/kerm/issues/317) |
| **P3 — Long-Term Parity Backlog** | Real-time kMeet call lifecycle (`conference_*` events, incoming/active banners, `POST_TYPES.CALL` card), embedded native `kerm-meet` call pane, Polls & Interactive Dialogs, kDrive integration, outbound voice recording & in-TUI playback, advanced Smart Paste & `Ctrl+Enter` modes, LaTeX math, Giphy GIF picker, rich media/YouTube previews, display/density preferences, cross-team search & additional locales, Teams & CPA, account security/audit, Insights & Backstage, and Desktop/OS capabilities & `WEBSOCKET_PORT_ERROR` escalation (Section 19). | [#147](https://github.com/skarab42/kerm/issues/147), [#186](https://github.com/skarab42/kerm/issues/186), [#216](https://github.com/skarab42/kerm/issues/216), [#318](https://github.com/skarab42/kerm/issues/318)–[#329](https://github.com/skarab42/kerm/issues/329) |

---

## Overview

Infomaniak kChat is a Mattermost frontend fork (React/Redux WebApp + `Client4` + Electron Desktop app) running on a custom Infomaniak PHP/Laravel backend, with three major architectural divergences:

1. **Pusher v7 Real-Time Transport:** Uses `pusher-js` with `/broadcasting/auth` instead of Mattermost's native `/api/v4/websocket`. Event payloads arrive as native JSON objects (not double-stringified JSON) over `private-team.*`, `presence-user.*`, `presence-teamUser.*`, and `presence-channel.*` channels.
2. **Integrated kSuite Ecosystem:** Multi-server/organization workspaces (`/api/v4/servers`), native **kMeet** calls (`/api/v4/conferences`), **Euria AI** (rewrite, summarize, translate, streaming), **kDrive** (upload/download), **voice messages with automatic transcription**, **scheduled absences**, **mail attachments**, **post reminders with postpone**, **kSuite plan quotas** (`409 quota-exceeded` + `quota_changed`), and Infomaniak Web Components (`<wc-user-panel>`, `<module-kdrive-component>`, `<module-products-component>`, `<wc-mail-attachment>`, etc.).
3. **Electron Desktop Client (`desktop-kChat`):** Multi-server sidebar, native kMeet call and DND-aware dialing windows, downloads manager, OS-native badges/tray/DND detection, `kchat://` deep links, `safeStorage`-encrypted OAuth tokens, auto-updater, spellchecker, and 12-step diagnostics.

---

## 1. Real-Time Transport (Pusher v7) & Connection Lifecycle

### 1.1 Configuration & Channel Topology
- **Client:** `pusher-js` (`key: 'kchat-key'`, `cluster: 'mt1'`, `forceTLS: true`, `enabledTransports: ['ws', 'wss']`, `activityTimeout: 10000ms`, `pongTimeout: 5000ms`). — ✅ Shipped (`kerm-chat-rt`)
- **Channel Auth:** `POST /broadcasting/auth` (session cookie on Web; `Authorization: Bearer <IKToken>` on Desktop). — ✅ Shipped
- **Echo Suppression:** On initial connect and every reconnect, sets `X-Socket-Id: <pusher_socket_id>` on all subsequent `Client4` HTTP requests so the backend excludes the sender from Pusher echoes. — ✅ Shipped
- **Subscribed Channels:**
  1. `private-team.{teamId}` — team-wide events for the active workspace. — ✅ Shipped
  2. `presence-user.{userId}` — global user events (numeric Infomaniak `user.user_id`) + outbound status client events. — ✅ Shipped *(outbound `client-user_update_active_status` 📋 P2)*
  3. `presence-teamUser.{teamUserId}` — team-scoped user events (UUID `user.id`) + outbound `client-unread_channel`. — ✅ Shipped *(`client-unread_channel` ⚪ N/A)*
  4. `presence-channel.{channelId}` — active channel presence + `client-user_typing` / `client-user_recording`. — ✅ Shipped *(`client-user_typing` & inbound `client-user_recording` ✅ Shipped; outbound voice recording 📋 P3)*
  5. **`threadPresenceChannel`** — dedicated `presence-channel.{threadChannelId}` subscription when an open RHS thread belongs to a different channel than the center pane. — 📋 P2
  6. **Other Servers / Workspaces (`subscribeToOtherTeams`)** — for each non-active kSuite workspace:
     - `presence-teamUser.{userId}` → listens for `badge_updated`, `conference_added`, `conference_deleted`. — 📋 P2
     - `private-team.{teamId}` → listens for `team_status_changed`. — 📋 P2

### 1.2 Reconnection, Backoff & State Resync
- **Failure Tracking:** Increments `connectFailCount`; tears down presence channels on error; displays critical `WEBSOCKET_PORT_ERROR` banner after `7` consecutive failures. — 🟡 Partial (reconnecting banner ✅ Shipped; `>= 7` failure escalation 📋 P3)
- **Jittered Resubscription:** Waits random `0..2000ms` (`JITTER_RANGE`) after reconnect before resubscribing all channels; retries every `2000ms` on `pusher:subscription_error`. — ✅ Shipped (`kerm-chat-rt` equal-jitter backoff + per-channel bounded retry + `RealtimeCommand::Wake`)
- **Desktop Token Refresh:** On reconnect, checks token expiry, refreshes the OAuth token, and re-initializes Pusher with the new Bearer header. — ⚪ N/A (`kerm-chat` uses static Bearer API tokens)
- **Full Reconnect Resync:** Refreshes sidebar categories, all team channels, scheduled posts, scheduled absences, channel memberships, preferences, sidebar profiles, client config, posts since `mostRecentPost.create_at` + **`GET /channels/{id}/deleted_posts?since=`** `[kChat]`, statuses for visible users, team unreads, CRT threads since `last_reply_at`, modified users, `getMyKSuites()`, plugins, drafts, active `getMyMeets()`, and URL call params. — 🟡 Partial (channels/statuses/posts/threads/`deleted_posts?since=`/scheduled/drafts/reminders/flagged/emojis/servers/conferences ✅ Shipped; incremental `posts?since=` & `scheduled_absence` 📋 P2; plugins 📋 P3)
- **HTTP Retry / Backoff:** Exponential backoff with jitter on idempotent reads (`429` honoring `Retry-After` up to 30s, `408`, `5xx`, and transient transport errors; non-idempotent mutations & `/broadcasting/auth` excluded). — ✅ Shipped (`kerm-chat-api`)

### 1.3 Real-Time Event Catalog

#### Server → Client Events
| Domain | Event Names | Behavior | Parity |
| --- | --- | --- | :-: |
| **Posts & Acknowledgements** | `posted`, `ephemeral_message`, `post_edited`, `post_deleted`, `post_unread`, `post_acknowledgement_added`, `post_acknowledgement_removed`, `persistent_notification_triggered` | Debounced (`100ms`, immediate for first 4, batched up to 200) for `posted`/`ephemeral_message`; hydrates profiles/statuses/groups/polls; updates CRT & unread counters; fires persistent urgent notifications. | ✅ Shipped |
| **Channels & Channel Groups** | `channel_created`, `channel_updated`, `channel_deleted`, `channel_restored`, `channel_converted`, `channel_member_updated`, `channel_scheme_updated`, `direct_added`, `group_added`, `multiple_channels_viewed`, `channel_group_added` `[kChat]`, `channel_group_removed` `[kChat]` | Sidebar sync, GM-to-private conversion, bulk mark-as-read, channel-linked group sync. | ✅ Shipped |
| **Threads (CRT)** | `thread_updated`, `thread_follow_changed`, `thread_read_changed` | Auto-follow on reply, immediate server mark-read if thread is open and focused, unread counts per thread/channel/team. | ✅ Shipped |
| **Users, Status & Typing** | `user_added`, `user_removed`, `user_updated`, `user_role_updated`, `user_activation_status_change`, `status_change`, `scheduled_absence_updated` `[kChat]`, `client-user_typing` `[kChat]`, `client-user_recording` `[kChat]` | Profiles, roles, presence, live scheduled absences, typing and voice-recording indicators. | 🟡 Partial (profiles/status/typing/inbound `client-user_recording` ✅; `scheduled_absence_updated` 📋 P2) |
| **Reactions & Emojis** | `reaction_added`, `reaction_removed`, `emoji_added` | Reaction updates and lazy custom emoji loading. | ✅ Shipped |
| **Drafts & Scheduled Posts** | `draft_created`, `draft_updated`, `draft_deleted`, `scheduled_post_created`, `scheduled_post_updated`, `scheduled_post_deleted` | Multi-device sync for drafts and scheduled posts. | 🟡 Partial (`scheduled_post_*` ✅; `draft_*` live events 📋 P2) |
| **Calls / kMeet `[kChat]`** | `conference_added`, `conference_deleted`, `conference_user_connected`, `conference_user_disconnected`, `conference_user_denied` | Incoming call ringing (including cross-server), participant list updates, ringtone cancellation, 1:1 decline handling. | 📋 P3 ([#216](https://github.com/skarab42/kerm/issues/216)) |
| **AI / Euria `[kChat]`** | `custom_mattermost-ai_postupdate` | Token-by-token streaming (`control: 'start' \| 'end'`, `next`) with auto-closing fenced code blocks. | 📋 P2 |
| **Preferences & Categories** | `preference_changed`, `preferences_changed`, `preferences_deleted`, `sidebar_category_created`, `sidebar_category_updated`, `sidebar_category_deleted`, `sidebar_category_order_updated` | Live preference updates, DM/GM visibility, sidebar category structure/order, and usage refresh. | ✅ Shipped |
| **Teams & Multi-kSuite** | `added_to_team`, `leave_team`, `update_team`, `update_team_scheme`, `delete_team`, `memberrole_updated`, `ksuite_added` `[kChat]`, `ksuite_deleted` `[kChat]`, `badge_updated` `[kChat]`, `team_status_changed` `[kChat]` | Team lifecycle, Desktop `update-teams` sync, cross-server badges and status updates. | 🟡 Partial (core team events ✅; `ksuite_*`/`badge_updated`/`team_status_changed` 📋 P2) |
| **Groups, Roles & CPA** | `received_group`, `group_member_add`, `group_member_deleted`, `received_group_associated_to_team`, `received_group_not_associated_to_team`, `received_group_associated_to_channel`, `received_group_not_associated_to_channel`, `role_added`, `role_removed`, `role_updated`, `custom_profile_attributes_field_{created,updated,deleted}`, `custom_profile_attributes_values_updated` | Custom/LDAP groups, role definitions, custom profile attributes. | 📋 P2 (groups) / 📋 P3 (roles/CPA) |
| **Plugins, Apps & Dialogs** | `plugin_enabled`, `plugin_disabled`, `plugin_statuses_changed`, `custom_com.mattermost.apps_{refresh_bindings,plugin_enabled,plugin_disabled}`, `open_dialog` | Dynamic plugin lifecycle, Apps bindings refresh, interactive dialog trigger. | 📋 P3 ([#186](https://github.com/skarab42/kerm/issues/186)) |
| **System & Quotas** | `hello`, `config_changed`, `license_changed`, `quota_changed` `[kChat]`, `cloud_payment_status_updated`, `cloud_subscription_changed`, `hosted_customer_signup_progress_updated`, `first_admin_visit_marketplace_status_received` | Client config/canary flags, live quota updates (`public_channels`, `private_channels`, `guests`, `pending_guests`, `members`, `incoming_webhooks`, `outgoing_webhooks`, `custom_emojis`). | 📋 P2 (`quota_changed`) / 📋 P3 (others) |

#### Client → Server Pusher Client Events
- `client-user_typing` (on `presence-channel.{id}`): `{channel_id, parent_id, user_id}` — ✅ Shipped
- `client-user_recording` `[kChat]` (on `presence-channel.{id}`): `{channel_id, parent_id, user_id}` — 🟡 Partial *(inbound indicator ✅ Shipped; outbound recording 📋 P3)*
- `client-user_update_active_status` (on `presence-user.{id}`): `{user_is_active, manual}` — 📋 P2 *(complementary auto-idle presence to REST `PUT /users/me/status`, enabling automatic `online` ↔ `away` transitions without overwriting manual statuses)*
- `client-get_statuses` & `client-get_statuses_by_ids` (on `presence-user.{id}`) — ⚪ N/A (handled via REST `POST /api/v4/users/status/ids`)
- `client-unread_channel` `[kChat]` (on `presence-teamUser.{id}`): `{unreadMessagesCount, serverId}` — ⚪ N/A *(unused legacy in official `webapp-kChat` — zero callers)*

---

## 2. REST API (`Client4`)

### 2.1 Headers & Response Conventions
- **Headers:** `Authorization: Bearer`, `X-XSRF-Token`, `X-CSRF-Token`, `X-Requested-With: XMLHttpRequest`, `Webapp-Version`, `X-Socket-Id`, `Connection-Id` (drafts, scheduled posts, `restorePostVersion`), `Desktop-Version` (conferences). — ✅ Shipped (`Authorization: Bearer` + `X-Socket-Id`)
- **Special Status Handling:** `401` with `data.result === 'redirect'` triggers logout; `409` with `data.id === 'quota-exceeded'` opens the kSuite upgrade dialog. — 🟡 Partial (`401` ✅; `409 quota-exceeded` feedback 📋 P2)
- **Content Types:** `application/json`, `application/x-ndjson`, and GraphQL (`POST /api/v5/graphql`). — ✅ Shipped (`application/json`)

### 2.2 Infomaniak / kChat-Specific Endpoints `[kChat]`
| Domain | Method & Path | `Client4` Method | Parity |
| --- | --- | --- | :-: |
| **Multi-Server / kSuite** | `GET /api/v4/servers`, `GET /api/v4/users/me/servers?user=true&status=true`, `POST https://{customUrl}.{baseDomain}/api/v4/users/ids` | `getTeams`, `getMyKSuites`, `getRemoteUsers` | ✅ Shipped (`getMyKSuites`) |
| **Desktop OAuth & Keepalive** | `GET /api/v4/desktop-login?challenge=`, `POST/DELETE {loginUrl}token`, `GET /api/v4/keepalive` | `getIKLogin`, `getIKLoginToken`, `refreshIKLoginToken`, `revokeIKLoginToken`, `keepAlive` | ⚪ N/A *(Desktop OAuth uses webview flow; `GET /api/v4/keepalive` is unused legacy in `webapp-kChat` — zero callers, webview cookie only)* |
| **kMeet / Conferences** | `GET/POST /api/v4/conferences`, `POST /api/v4/conferences/{id}/{answer,decline,cancel}` | `getMeets`, `startMeet`, `acceptIncomingMeetCall`, `declineIncomingMeetCall`, `cancelMeet` | ✅ Shipped (REST); real-time events 📋 P3 ([#216](https://github.com/skarab42/kerm/issues/216)); native embed 📋 P3 ([#147](https://github.com/skarab42/kerm/issues/147)) |
| **kDrive** | `POST /api/v4/files/{id}/drive/upload`, `POST /api/v4/files/drive/download` | `uploadToKdrive`, `downloadFromKdrive` | 📋 P3 |
| **AI / Euria** | `POST /api/v4/posts/{id}/{summarize,translate,stop,regenerate,postback_summary}`, `POST /api/v4/posts/rewrite` | `doSummarize`, `translatePost`, `doStopGenerating`, `doRegenerate`, `doPostbackSummary`, `getAIRewrittenMessage` | 📋 P2 |
| **Polls** | `GET /api/v4/polls/{pollId}` | `getPollMetadata` | 📋 P3 ([#186](https://github.com/skarab42/kerm/issues/186)) |
| **Post Reminders** | `POST/DELETE /api/v4/users/{uid}/posts/{pid}/reminder` (plus `GET /api/v4/users/me/reminders`, `DELETE /api/v4/users/me/reminders/{id}`) | `addPostReminder`, `markPostReminderAsDone` | ✅ Shipped (postpone buttons 📋 P2) |
| **Scheduled Drafts & Posts** | `PUT/DELETE /api/v4/drafts/{id}`, `POST /api/v4/posts/schedule`, `GET /api/v4/posts/scheduled/team/{tid}`, `PUT/DELETE /api/v4/posts/schedule/{id}` | `updateScheduledDraft`, `deleteScheduledDraft`, `createScheduledPost`, `getScheduledPosts`, `updateScheduledPost`, `deleteScheduledPost` | ✅ Shipped |
| **Deleted Posts & Edit History** | `GET /api/v4/channels/{cid}/deleted_posts?since=`, `GET /api/v4/posts/{pid}/edit_history`, `POST /api/v4/posts/{pid}/restore/{vid}`, `GET /api/v4/posts/{pid}/info` | `getDeletedPostsIds`, `getPostEditHistory`, `restorePostVersion`, `getPostInfo` | ✅ Shipped *(deleted-posts resync, edit history, version restore & post info — [#296](https://github.com/skarab42/kerm/issues/296))* |
| **Guests & Invitations** | `GET /api/v4/channels/{cid}/members/{list_guest,pending_guest}`, `POST /api/v4/channels/{cid}/members/invite`, `DELETE /api/v4/teams/invites/email` (body `{id}`) | `getChannelGuestMembers`, `getChannelPendingGuests`, `notifyMember`, `cancelPendingGuestInvite` | ✅ Shipped |
| **Bulk Read** | `POST /api/v4/channels/members/me/mark_read` | `readMultipleChannels` | ✅ Shipped |
| **Channel Groups (quirk)** | `GET /api/v4/channels/{cid}/groups` (returns `Group[]` directly instead of `{groups, total_group_count}`) | `getGroupsAssociatedToChannel` | ✅ Shipped |
| **Scheduled Absences** | `GET /api/v4/teams/{tid}/members?page=N&per_page=200&status=1` (`member.scheduled_absence` inline) | `getTeamMembers` | 📋 P2 |
| **Usage & Image Proxy** | `GET /api/v4/usage`, `GET /api/v4/image?url=` | `getUsage`, external image proxy | 🟡 Partial (external image proxy ✅ Shipped ([#299](https://github.com/skarab42/kerm/issues/299)); `GET /api/v4/usage` 📋 P2) |

### 2.3 Standard Mattermost v4 Endpoint Families Present
- **Users & Auth:** Profiles CRUD/search/autocomplete, presence & custom status, avatars, login/logout/OAuth/MFA/sessions/personal access tokens/audits/ToS. — 🟡 Partial (profiles/search/status ✅; auth/security modals 📋 P3)
- **Teams:** CRUD, icons, stats, members/roles, email & guest invites, unreads. — 🟡 Partial (unreads ✅; team management 📋 P3)
- **Channels & Categories:** Public/private/DM/GM CRUD, search/autocomplete, archive/unarchive, privacy toggle, GM-to-private conversion, members/roles/`notify_props`/view, sidebar categories & order. — ✅ Shipped (read/view/DM/GM/`notify_props`/full sidebar category CRUD, order, sort & batch mark-read, channel create/browse/search/join/patch/archive/restore/privacy, plus GM creation/search/hide-close & GM→Private conversion)
- **Posts, Threads, Reactions, Acknowledgements, Drafts:** CRUD, pagination (`since`/`before`/`after`/`unread`), pin/unpin, flagged, move thread, set unread, search, CRT threads (list/read/unread/follow), reactions, `ack`, drafts. — ✅ Shipped (CRUD/pagination/pin/flagged/move thread/search/CRT/`set_unread`/reactions/`ack`/drafts)
- **Files:** Upload, download/thumbnail/preview/info/public link, file search. — 🟡 Partial (upload/download/file search ✅; public link 📋 P2 ([#304](https://github.com/skarab42/kerm/issues/304)))
- **Preferences, Custom Emojis, Bots, Roles, Schemes, Groups, Integrations (webhooks, slash commands, OAuth apps, dialogs, Apps Framework, plugins, marketplace), Remote Clusters/Shared Channels, CPA, Insights, Reports, Data Retention, Jobs, Cloud/Usage/Limits, Admin/System.** — 🟡 Partial (custom emojis, slash commands, cloud limits, flagged & sidebar prefs ✅; groups/usage 📋 P2; integrations/admin/analytics 📋 P3)

---

## 3. Messaging, Composer & Editor

### 3.1 Advanced Text Editor (`advanced_text_editor`)
- Unified composer across center channel (`post_textbox`), RHS thread replies (`reply_textbox`), inline edit (`edit_textbox`), and scheduled post editing. — ✅ Shipped
- **Formatting Toolbar** (collapsible per context, persisted in preferences, responsive overflow via `ResizeObserver`):
  - **9 Markdown controls:** Bold (`**`), Italic (`*`), Strikethrough (`~~`), Heading (`### `), Link (`[text](url)`), Code (inline/fenced), Blockquote (`> `), Unordered list (`- `), Ordered list (`1. `, auto-incremented). — ✅ Shipped *(8 keyboard formatting shortcuts in main & thread composers — [#297](https://github.com/skarab42/kerm/issues/297); visual toolbar & heading button ⚪ N/A in TUI)*
  - **Additional controls:** Message Priority picker (✅ Shipped [#209](https://github.com/skarab42/kerm/issues/209), [#262](https://github.com/skarab42/kerm/issues/262)), Poll button (`/poll`, hidden in RHS replies — 📋 P3 [#186](https://github.com/skarab42/kerm/issues/186)), **Euria AI Rewrite** `[kChat]` (pinned — 📋 P2), plugin toolbar buttons (📋 P3).
  - **Live Markdown Preview:** Toggled via toolbar button or `Ctrl+Alt+P` / `Cmd+Shift+P`. — ✅ Shipped *(docked Live Markdown Preview via `Ctrl+Alt+P` in main & thread composers — [#297](https://github.com/skarab42/kerm/issues/297))*
- **Keyboard Ergonomics:** Send on `Enter` or `Ctrl/Cmd+Enter` (3 modes, including code-block-only mode that auto-closes open triple-backtick fences — 📋 P3), `Up` on empty input → edit latest editable post (✅ via `Ctrl+E` in composer), `Shift+Up` → reply to latest post in RHS (🟡 Partial — `t`/`Enter` on selected post in stream; no composer shortcut), `Ctrl/Cmd+Up/Down` → cycle sent message history (✅ via `Up`/`Down`), `Ctrl/Cmd+Shift+\` → open reaction picker on latest post (🟡 Partial — `r` on selected post in stream; no composer shortcut), `Esc` → cancel edit/blur (✅), clearing text in edit mode → opens `DeletePostModal` (⚪ N/A — intentional TUI behavior).
- **Smart Paste:** Pasting a URL over selected text wraps it as `[selection](url)`; pasting GitHub code tables wraps in a fenced code block; pasting HTML tables/links (≤ 1 MiB) converts to Markdown via `turndownService`; `Ctrl/Cmd+Shift+V` pastes plain text; pasting images/files uploads directly as attachments. — 🟡 Partial (image/file paste & drop ✅; URL-wrap & HTML→Markdown 📋 P3)
- **Validation & Confirmations:** Enforces `MaxPostSize`, opens `NotifyConfirmModal` when mentioning `@all`/`@channel`/`@here` or user groups above `NOTIFY_ALL_MEMBERS` (showing member count and timezone count), and shows an ephemeral warning when mentioning non-members in a private channel. — 🟡 Partial (`MaxPostSize` enforcement + live counter and `@all`/`@channel`/`@here` confirmation modal ✅ Shipped; `@group`, timezone count & private-channel non-member warning 📋 P2)
- **Input Guards & Context Indicators:**
  - **`IkChannelInputGuard` `[kChat]`:** Hides composer for non-members of private channels; renders `BannerJoinChannel` ("Join channel") when previewing an unjoined public channel. — ✅ Shipped (Public Channel Preview Mode with read-only join banner)
  - Read-only channel enforcement (`!CREATE_POST`) and shared DM/GM guards (deactivated DM read-only guard ✅ Shipped).
  - **`PostBoxIndicator`:** Teammate local time in DMs (`RemoteUserHour` — 📋 P2), scheduled posts banner for current channel/thread (📋 P2), and **`AbsenceIndicator` `[kChat]`** (ongoing/upcoming scheduled absence in DMs with live boundary timers — 📋 P2).

### 3.2 Autocomplete (`components/suggestion/`)
- `@`: Users (Unicode-normalized matching across username, first/last name, nickname, channel members + non-members), custom/LDAP user groups, special mentions (`@here`, `@channel`, `@all`). — 🟡 Partial (local members, diacritic normalization & server user search ✅ Shipped; `@group` 📋 P2)
- `~`: Joined and server-searched public/private channels (ignores `~~` strikethrough). — 🟡 Partial (joined channels ignoring `~~` strikethrough ✅ Shipped; unjoined server channel search 📋 P2)
- `:`: System and custom emojis (min 2 chars, respects skin tone and recents; also active after `+`/`-` for `+:emoji:` / `-:emoji:` reactions). — 🟡 Partial (inline `:` autocomplete ✅; `+:emoji:`/`-:emoji:` & recents/skin tone 📋 P2)
- `/`: Server slash commands + Mattermost Apps command parser with argument hints. — 🟡 Partial (local + server command names with `hint` & `description` detail bar ✅ Shipped; Apps parser 📋 P3)

### 3.3 Markdown, Code & LaTeX Rendering
- Full GFM, autolinks, hashtags, channel links, user/group mentions, passive keyword highlighting (`highlight_keys`), system/custom emojis, image proxy. — 🟡 Partial (GFM, autolinks, emojis, `@mentions`/`#hashtags`/`~channels` highlighting, and external image proxy ✅ Shipped ([#299](https://github.com/skarab42/kerm/issues/299)); `highlight_keys` 📋 P2)
- **Code Blocks:** Async Highlight.js syntax highlighting, language header, line numbers, one-click Copy button, search-term overlay highlighting, `html` forced to `xml` (XSS mitigation). — ✅ Shipped (`syntect` highlighting, language header, line numbers configurable via `[chat] code_line_numbers`, and per-block copy `Y` with multi-block picker — [#298](https://github.com/skarab42/kerm/issues/298))
- **LaTeX:** Lazy-loaded KaTeX for block math (`LatexBlock`) and inline math (`$...$`, `LatexInline`), falling back to `latex` code blocks when disabled. — 📋 P3 *(Deferred — not prioritized for the current TUI milestone)*

---

## 4. Special Post Types & Post Actions

| Feature | Details | Parity |
| --- | --- | :-: |
| **Priority, Acknowledgements & Persistent Notifications** | Priority levels: `Standard`, `Important`, `Urgent`. **Request Acknowledgement** adds an interactive `Acknowledge` button, counter, and hover popover with user list/timestamps (un-acknowledge allowed within 5 minutes). **Persistent Notifications** (for `Urgent` posts) repeatedly notify recipients until acknowledged or replied to. | ✅ Shipped *(channel root posts, drafts & scheduled posts, composer picker `Alt+m` / `/priority`, `a`/`A` ack actions & detail modal, persistent notifications — [#209](https://github.com/skarab42/kerm/issues/209), [#262](https://github.com/skarab42/kerm/issues/262))* |
| **Polls (`post_poll`)** | Center-channel toolbar button invokes `/poll`; metadata loaded via `GET /api/v4/polls/{id}`. | 📋 P3 ([#186](https://github.com/skarab42/kerm/issues/186)) |
| **Scheduled Posts (`schedule_post`)** | Split send button dropdown: *Tomorrow 8:00 AM* (handles midnight–8 AM ambiguity), *Next Monday 8:00 AM*, recently used custom date, and *Custom date & time* modal (displays teammate's local time in DMs; kSuite quota-gated). Managed in Drafts → **Scheduled** tab (inline edit, reschedule, send now, copy text, delete, delivery error badges). | 🟡 Partial → 📋 P2 (core scheduling, presets, edit/reschedule/send-now/delete ✅; channel banner, copy text, DM local time 📋 P2) |
| **Drafts (`drafts`)** | Debounced auto-save + server sync per channel/thread. Global Drafts page (`/:team/drafts`) with **Drafts** and **Scheduled** tabs, count badges, filters, validation errors, and edit/schedule/send/delete actions. | 🟡 Partial → 📋 P2 (auto-save on switch/close, global view, retry delete ✅; debounced typing save, attachment-only drafts, schedule/send from list 📋 P2) |
| **Post Reminders `[kChat]`** | Dot-menu presets: `30 mins`, `1 hour`, `2 hours`, `Tomorrow` (8:00 AM), `Monday` (8:00 AM), `Custom` (kSuite quota-gated). Reminder bot posts include **`IkPostponeReminderButtons`** ("Mark as done" + "Postpone" dropdown) and interactive ephemeral `ReminderList`. | 🟡 Partial → 📋 P2 (picker `m`, `/reminders` modal, presets & custom date ✅; `IkPostponeReminderButtons` 📋 P2) |
| **Post Edit History & Restore** | RHS panel listing all historical revisions (`getPostEditHistory`) with one-click version restore (`restorePostVersion`). | ✅ Shipped *(Edit History modal `E` with responsive split/stacked layout, Diff/Full preview toggle `d`, inline restore confirmation `r`/`Enter`, `403` error feedback, and live stream/thread sync — [#296](https://github.com/skarab42/kerm/issues/296))* |
| **Forward Post (`forward_post_modal`)** | Dot-menu shortcut `Shift+F` (non-system posts outside DM/GM): channel/DM picker, optional comment, live preview, and privacy restriction banner for private channel posts. | ✅ Shipped *(channel/DM picker, optional comment, preview card, private-channel restriction banner — [#294](https://github.com/skarab42/kerm/issues/294))* |
| **Move Thread (`move_thread_modal`)** | Dot-menu shortcut `W`: moves an entire thread to another public/private channel (`moveThread`), emitting `WRANGLER` system posts. | ✅ Shipped *(filterable public/private destination picker `W`, thread root resolution, `403`/`501` feedback, and localized `WRANGLER` system posts with OSC 8 permalinks — [#295](https://github.com/skarab42/kerm/issues/295))* |
| **Hover Bar & Dot Menu (`dot_menu`)** | Hover bar: 1–3 quick reactions, add reaction, save, reply, plugin/actions menus. Dot menu (single-key shortcuts when open): Reply (`R`), Forward (`Shift+F`), Follow/Unfollow (`F`), Mark unread (`U`), Remind submenu, Save (`S`), Pin (`P`), **AI Summarize** `[kChat]`, **Translate** `[kChat]`, Copy link (`K`), Copy text (`C`), Copy ID, **Download all as ZIP** (`>1` file), Move thread (`W`), Edit (`E`, respects `postEditTimeLimit`), Delete (`Delete`). | 🟡 Partial (Reply, React, Save, Pin `P`, Remind, Forward `F`, Move thread `W`, Mark unread `U`, Copy text `y`, Copy link `K`, Copy ID `I`, Edit, Delete ✅; AI, ZIP 📋 P2) |
| **Attachments & Special Post Types** | Slack-style message attachments with interactive buttons/selects, Apps Embedded Bindings, **RHS Info Cards** (`post.props.card`), **Permalink previews**, **Mail Attachments `[kChat]`** (`POST_TYPES.MAIL_ATTACHMENT` → `<wc-mail-attachment>`), **kMeet Call Cards `[kChat]`** (`POST_TYPES.CALL`), **Voice Messages `[kChat]`** (`POST_TYPES.VOICE`), and system messages (join/leave/add/remove, header/purpose, archive/unarchive, privacy change, GM conversion, `/me`, `WRANGLER`, `REMINDER`). | 🟡 Partial (Slack cards, permalink previews, voice messages, `MAIL_ATTACHMENT` email cards, `props.card` RHS info cards (`C`), system & `WRANGLER` messages ✅ ([#298](https://github.com/skarab42/kerm/issues/298)); `CALL` 📋 P3 ([#216](https://github.com/skarab42/kerm/issues/216)); interactive buttons/Apps 📋 P3) |

---

## 5. Reactions, Emojis & GIFs

- **Reactions:** Click-to-toggle, `UniqueEmojiReactionLimitPerPost` enforcement (`ReactionLimitReachedModal`), **text shortcuts** `+:emoji:` / `-:emoji:` targeting the latest interactable post, and **one-click quick reactions** on hover (3 recent emojis in center channel, 1 in narrow RHS). — 🟡 Partial (keyboard reaction picker & quick reactions ✅; mouse click on pills, `+:emoji:`/`-:emoji:` 📋 P2)
- **Emoji Picker:** Virtualized grid (`react-window`), keyboard navigation, instant search + server custom-emoji search, persisted **skin tone selector** (`emoji--emoji_skintone`), **recent emojis** (up to 27 weighted by `usageCount`), lazy custom emoji loading, and "Add Custom Emoji" link. — 🟡 Partial (search + custom emojis ✅; dynamic recents & skin tone 📋 P2)
- **GIF Picker:** Tabbed alongside Emoji Picker, powered by **Giphy** (Trending default + Search, 2-column grid, 10 items/page); inserts `![alt](fixed_height_url)`. — 📋 P3 *(Deferred — not prioritized for the current TUI milestone)*

---

## 6. Threads (Collapsed Reply Threads — CRT)

- **Global Threads View (`/:team/threads/:threadId?`):**
  - Split virtualized `ThreadList` (infinite scroll) + `ThreadPane` (`ThreadViewer`). — ✅ Shipped (`Ctrl+T` / `/threads`)
  - **Followed threads** vs **Unreads** tabs (with unread indicator), `Up`/`Down` keyboard navigation, **Mark all as read** (with confirmation modal). — 🟡 Partial (tabs, nav, mark-all-read ✅; confirmation modal 📋 P2)
  - Per-thread menu: Follow/Unfollow, Open in channel, Mark read/unread, **AI Summarize** `[kChat]`, Save/Unsave, Copy link. — 🟡 Partial (follow/open/read/unread/copy link `K` ✅; AI Summarize 📋 P2)
- **In-Channel Thread Footer (`thread_footer`):** Unread dot, stacked participant avatars, reply count button, inline **Follow/Following** toggle, relative last-reply timestamp. — 🟡 Partial (`↳ N rep` badge ✅; unread dot, participants, follow toggle, last-reply timestamp 📋 P2)
- **RHS Thread (`rhs_thread`):** Virtualized replies, root post divider, inline composer, header follow toggle, expand/collapse RHS; marking a post unread under CRT auto-follows the thread. — 🟡 Partial (inline thread pane & composer ✅; header follow toggle & expand/collapse 📋 P2)
- **Navigation & Banners:** Permalink view (`/:team/pl/:postId`) with highlight, `NewRepliesBanner` ("Jump to new messages"), and `ScrollToBottomToast` ("Jump to recents"). — 🟡 Partial (in-app permalink jump `g` ✅; `NewRepliesBanner` / `ScrollToBottomToast` 📋 P2)

---

## 7. Voice Messages, Files, Media & Embeds

### 7.1 Voice Messages `[kChat]` (`components/voice/`, `use_voice_message.tsx`)
- **Recording:** Composer microphone button (mutually exclusive with text and regular attachments), live `<canvas>` waveform, `M:SS` timer, max duration auto-stop, `Enter` to finish, `client-user_recording` WebSocket event, dedicated upload progress and error states. — 📋 P3 *(inbound `client-user_recording` indicator ✅ Shipped)*
- **Playback & Transcription:** **WaveSurfer** waveform player with play/pause, elapsed/duration, **playback speed toggle `1x` → `2x` → `3x`** (persisted in `localStorage`), direct download, collapsible player ("Listen to the message"), and **automatic audio transcription** (`metadata.files[0].transcript.text`, loading spinner while processing, 300-char truncation with *Show more / Show less*). — ✅ Shipped *(inline voice card with duration, automatic transcription with 300-char collapse/`Space` toggle, `y` copy transcript, `o` play in OS default player, `s` save; in-TUI waveform & playback speed 📋 P3)*

### 7.2 Files & Previews
- **Upload:** Paperclip menu (local device + plugins including **kDrive** `[kChat]`), scoped drag-and-drop overlays (`center`, `RHS`, `thread`, `edit_post`), clipboard paste, `Ctrl/Cmd+U`. Validates count/size/empty files, tracks per-file XHR progress, supports removal/cancellation and editing attachments on existing posts. — 🟡 Partial (`/attach`, clipboard PNG, drag-and-drop ✅; upload progress, single-file removal, count limit, edit post attachments 📋 P2; kDrive 📋 P3)
- **Preview Modal (`file_preview_modal`)** (`Left`/`Right` gallery navigation):
  - **Images** (zoom in/out/reset), **PDFs** (zoom + direct **Print** via iframe), **Audio & Video**, **Code / Text** (syntax highlighting + Copy content), **Office Documents via OnlyOffice `[kChat]`** (`OnlyofficePreview`), **Archived / Generic** + plugin previews. — 🟡 Partial (in-TUI PNG/JPEG/GIF/WebP image gallery + `syntect` code/text/SVG-XML preview + copy content `y` via `v` ✅; Office/PDF/video 📋 P3)
- **Attachment Actions:** Single download, **Download all as ZIP** (posts with `>1` file), **Public link**, **Save to kDrive `[kChat]`**. — 🟡 Partial (single open `o` & save `s` ✅; ZIP & public link 📋 P2; kDrive 📋 P3)
- **Rich Embeds:** **YouTube** (timestamp support, thumbnail + lazy sandboxed iframe, collapsible), **OpenGraph** link cards (collapsible, `/collapse` & `/expand`), **External/Markdown images** (proxy + per-image collapse + `SingleImageView`). — 🟡 Partial (OpenGraph previews, inline Markdown images with bounded half-block thumbnails, external image proxy, per-item `Space` collapse/expand & `/collapse`/`/expand` ✅ Shipped ([#299](https://github.com/skarab42/kerm/issues/299)); YouTube embed 📋 P3)

---

## 8. Slash Commands (`/`)

- **Client-Handled (`actions/command.ts`):** `/search <term>` (✅), `/shortcuts` (✅), `/leave` (blocked inside reply threads — ✅), `/settings` (⚪ web-only), `/marketplace` (📋 P3), `/collapse` & `/expand` (local reset + server persistence — ✅ Shipped ([#299](https://github.com/skarab42/kerm/issues/299))), `/logout` (✅).
- **Composer-Intercepted (`use_submit.tsx`):** `/online`, `/away`, `/dnd`, `/offline` (✅; opens `ResetStatusModal` if currently `ooo` — 📋 P2), `/header` (no args → opens modal — ✅ Shipped), `/purpose` (no args, non-DM/GM → opens modal — ✅ Shipped).
- **UI / Plugin / Apps Flows:** `/poll` (Poll toolbar button — 📋 P3 [#186](https://github.com/skarab42/kerm/issues/186)), **Mattermost Apps** commands (`OK`/`FORM`/`NAVIGATE` — 📋 P3 [#186](https://github.com/skarab42/kerm/issues/186)), and plugin `runSlashCommandWillBePostedHooks` (e.g., `/call start` — ✅ via `/meet`).
- **Server-Executed Fallback (`Client4.executeCommand`):** All other commands (`/me`, `/shrug`, `/echo`, `/invite`, `/kick`, `/remove`, `/join`, `/open`, `/mute`, `/msg`, `/groupmsg`, `/rename`, `/code`, `/help`, `/status`, `/remind`, `/kmeet`, etc.), supporting `trigger_id` (Interactive Dialogs — 📋 P3 [#186](https://github.com/skarab42/kerm/issues/186)), `goto_location` (notice ✅), and second-submit plain-text fallback (`ignoreSlash: true` — ✅ via `//` escape).

---

## 9. Channels, DMs/GMs, Categories, Sidebar & Navigation

### 9.1 Sidebar, Categories & Navigation
- **Resizable LHS & RHS** with magnetic snapping; static LHS pages (**Global Threads**, **Drafts**, **Activity & Insights**) included in `Alt+Up/Down` navigation. — 🟡 Partial (Threads/Drafts pinned ✅; resizable panes 📋 P2; `Alt+Up/Down` intentionally stays on channels ⚪ N/A; Activity & Insights 📋 P3)
- **Categories:** `FAVORITES`, `CHANNELS`, `DIRECT_MESSAGES`, `CUSTOM`, plus optional `UNREADS` section. Create/rename/delete custom categories (kSuite `sidebar_categories` quota-gated `[kChat]`), collapse/expand, mute category, and **Mark Category as Read `[kChat]`** (`readMultipleChannels` + confirmation modal). — ✅ Shipped
- **Sorting & Filters:** *Manual*, *Alphabetical*, *Recent Activity*; DM/GM visible limit (`10`/`15`/`20`/`40`/`All`); **Unread-only filter** (`Ctrl+Shift+U`); floating top/bottom off-screen unread indicators with spring-animated scroll. — 🟡 Partial (per-category *Manual*/*Alphabetical*/*Recent Activity* sort modes `s`/`/category sort`, `UNREADS` section `u`/`/unreads`, `Ctrl+Shift+U` unread-only filter & local progressive `▾ Show more (+N)` section pagination ✅; server-synced `limit_visible_dms_gms` & floating off-screen unread indicators 📋 P2)
- **Drag-and-Drop & Multi-Select:** Reorder categories and move single or multi-selected channels (`Move to…` submenu or drag-and-drop with DM/channel drop guards), `Esc` to clear selection. — 🟡 Partial (unified interactive keyboard Move/Reorder mode for categories and channels via `Shift+Up/Down`/`K`/`J` or Sidebar Actions `a` → `Move / Reorder`, plus `Move to…` modal `M`/`/category move` ✅; mouse drag-and-drop & multi-select 📋 P2)
- **Quick Switcher (`Ctrl+K` / `Cmd+K`):** Searches joined channels, DMs/GMs, and unjoined public channels (auto-joins on selection). — ✅ Shipped
- **Multi-Server & Multi-Team:** **`SwitchServer` `[kChat]`** (web dropdown listing all kSuite organizations with live unread/mention badges) + `TeamSidebar` (drag-and-drop reorder, urgent indicators, `1–9` shortcut overlay on `Ctrl+Alt` hold). — 🟡 Partial (`/ws` workspace picker with static `Server.badges` ✅; live multi-workspace badges & `Ctrl+Alt+[1-9]` 📋 P2)
- **Global Header & App Bar:** Global search, Recent Mentions, Saved Posts, RHS Settings button, Infomaniak Web Components (`<module-news-component>`, `<module-products-component>`, `<wc-user-panel>`, `<wc-mev-event-crud-modal-view>`), and plugin App Bar rail. — 🟡 Partial (search, Recent Mentions & saved ✅; kSuite Web Components & App Bar 📋 P3)

### 9.2 Channel Lifecycle & DMs/GMs
- **Creation & Discovery:** Public/private channels (with kSuite quota indicators `[kChat]`), `BrowseChannels` directory (All/Public/Private/Archived filters, hide joined, member counts), and **Public Channel Preview Mode `[kChat]`** (`previewChannel` without joining + "Join channel" banner). — ✅ Shipped
- **Channel Management:** Favorite, Mute, Notification Preferences, Rename, Edit Header/Purpose, **Bidirectional Public ↔ Private Conversion `[kChat]`** (quota-gated), Archive/Unarchive, Copy Link, Pinned Posts, Channel Files. — ✅ Shipped
- **Channel Info & Members RHS:** Info panel + Members panel grouped into **CHANNEL ADMINS**, **TEAMS (linked groups) `[kChat]`**, **MEMBERS**, and **PENDING INVITATIONS `[kChat]`** (hidden from guests), with search (`>= 20` members), pagination, role management, and removal. — ✅ Shipped (`Ctrl+Alt+I` / `Alt+i`, `/info`, `/members`)
- **Infomaniak Leave & Removal Guards `[kChat]`:**
  - **Group-Linked Block (`IkLeaveChannelGroupBlockedModal` / `IkMemberInGroupModal`):** Prevents leaving or removing a member who belongs to a group ("team") linked to the channel. — 📋 P2
  - **Private Channel Guard (`IkLeaveChannelModal`):** `MUST_TRANSFER` (last admin must promote another active non-guest/non-bot member), `MUST_BLOCK` (last member prompted to archive), `ADMIN_WARNING`. — 📋 P2
- **DMs & GMs:** Open/create (`Ctrl+Shift+K`, searches users + existing GMs), **max 8 participants** (`MAX_USERS_IN_GM`), **Self-DM** personal notes (`{name} (you)`), read-only history for deactivated users, close/hide conversation, **Convert GM to Private Channel** (always targets current team on kChat; forbidden for guests). — ✅ Shipped (`Ctrl+Shift+K` multi-select DM/GM picker up to 7 peers + GM search, Self-DM, deactivated DM read-only guard, hide/close DM/GM via `x`/`/close`/Actions with auto-unhide, and `/channel convert [name]` / Actions GM→Private modal)

---

## 10. Teams, User Groups (`@group`), Guests & Profiles

- **Teams:** Multi-step creation, team directory, members/roles, leave team, invitation modal (invite members or guests up to 10 per batch, regenerable invite link, guest quota tracking `[kChat]`). — 📋 P3 *(Deferred — not prioritized for the current TUI milestone)*
- **User Groups:** Custom `@group` creation and membership management, plus channel-linked groups ("TEAMS"). — 📋 P2
- **Guests:** `GuestTag` badges, **`GuestBanner` & `GuestListPopover` `[kChat]`** (conversation banner + external users list), **`PendingGuestsDropdown` `[kChat]`** (cancel single or multi-channel pending guest invites), and restrictions (cannot leave via header menu, cannot convert GM→Private, excluded from admin transfer, dedicated onboarding tour). — 📋 P2
- **Profiles & Account Menu:** Profile popover with avatar, presence + **scheduled absence `[kChat]`**, last active, full name/username/role/email, custom status, timezone, CPA fields, quick actions (**Message**, **Add to Channel**, **Call**). Account menu replaced by **`<wc-user-panel>` `[kChat]`** on kSuite. — 📋 P2 (profile card/popover) / 📋 P3 (CPA & kSuite user panel)

---

## 11. Search & Filtering

- **Modes:** **Messages**, **Files**, and plugin search tabs; **Cross-team selector** (`All teams` strips `in:`/`from:` with reset notice). — 🟡 Partial (Messages & Files ✅ Shipped; cross-team & plugin tabs 📋 P3)
- **Search Operators (with autocomplete):**
  - `from:` (users), `in:` / `channel:` (channels; `@` filters to DM/GM), `on:` / `before:` / `after:` (date presets & `YYYY-MM-DD`), `ext:` (files only; 9 presets + all known extensions), `-term` (exclusion), `"exact phrase"`, `*` (wildcard). — ✅ Shipped (server query support, inline operator autocomplete, and matched-term snippet highlighting)
- **File Type Filter Menu (File Search & Channel Files):** `all`, `documents`, `spreadsheets`, `presentations`, `code`, `images`, `audio`, `video`. — ✅ Shipped (File Search & Channel Files filter chips `Alt+←/→`)
- **Pagination & Actions:** Message + file search (`20`/page, infinite auto-prefetch), permalink jump, file preview (`Enter`) / external open (`Ctrl+O`) / parent-post jump (`Ctrl+G`), kSuite history limit banners. — ✅ Shipped
- **Dedicated RHS Views:** **Recent Mentions** (`Ctrl+Shift+M` / `/mentions` — ✅ Shipped), **Saved / Flagged Posts** (`flagged_post` — ✅), **Pinned Posts** (per channel, `/pins` / `Alt+p` — ✅ Shipped), **Channel Files** (`Ctrl+Alt+I` → `Files` — ✅ Shipped).

---

## 12. Presence, Custom Status, DND & Scheduled Absences

- **Presence States:** `online`, `away`, `dnd`, `offline`, `ooo` (auto-responder), **`absence` `[kChat]`** (scheduled absence). — 🟡 Partial (`online`/`away`/`dnd`/`offline` ✅; `ooo` & `absence` 📋 P2)
- **Polling & Reset:** Batched status polling for visible authors + open DMs; `ResetStatusModal` on return if status is manual or `ooo` (with "Do not ask me again"). — 🟡 Partial (batched status fetch ✅; `ResetStatusModal` 📋 P2)
- **Do Not Disturb (DND):** Presets *Don't clear*, *30 mins*, *1 hour*, *2 hours*, *Tomorrow 9:00 AM*, *Custom date & time* (15-min increments) + inline `DndBanner` in conversations. — 📋 P2
- **Custom Status:** Emoji + text (max 100 chars), 5 default suggestions (*In a meeting*, *Out for lunch*, *Out sick*, *Working from home*, *On a vacation*), recent custom statuses (reusable/removable), expiry presets (*Don't clear*, *30 mins*, *1 hour*, *4 hours*, *Today*, *This week*, *Custom date & time*). — 🟡 Partial (`/status :emoji: text` & clear ✅; picker input, expiry, suggestions & recents 📋 P2)
- **Scheduled Absences `[kChat]`:** Loaded via `getTeamMembers(..., {status: '1'})` + real-time `scheduled_absence_updated`; shown in DM composer (`AbsenceIndicator` with live boundary timers), headers, member lists, popovers, switcher, and forward modal; managed via **`<wc-mev-event-crud-modal-view standalone="absence">`**. — 📋 P2 (display) / 📋 P3 (CRUD modal)
- **Live Indicators:** Typing (`is typing...` — ✅), voice recording (`is recording...` `[kChat]` — ✅), unread/mention badges (document title `OSC 0` ✅; Desktop/iframe bridge 📋 P3).

---

## 13. Notifications

- **Global Settings (`user.notify_props` + preferences):**
  - **Desktop:** `all` / `mention` / `none` + `desktop_threads` (`all`/`mention` under CRT). — 🟡 Partial (local `[chat.notifications]` ✅; server `user.notify_props` sync 📋 P2)
  - **Mobile Push:** Independent `push`, `push_threads`, and `push_status` (`online`/`away`/`offline`). — 📋 P2
  - **Sounds:** Desktop toggle + 6 sounds (`Bing`, `Crackle`, `Down`, `Hello`, `Ripple`, `Upstairs`) + call sounds (`Ring`, `OutgoingRing`, `Dynamic`, `Calm`, `Urgent`, `Cheerful`). — 🟡 Partial (terminal `BEL` ✅; per-channel sound & reset 📋 P2)
  - **Email:** Toggle + `email_threads` + interval (Modal: 30s / 15m / 1h / Never; **kChat RHS `[kChat]`**: *Once a day* 06:00–08:00 or *Once a week* Monday 06:00–08:00 or *Never*). — 📋 P3
  - **Keywords:** Case-sensitive first name, custom `mention_keys`, channel-wide mentions (`@channel`/`@all`/`@here`), and passive **`highlight_keys`** (highlight without notification). — 🟡 Partial (username + channel-wide mentions ✅; custom `mention_keys` & passive `highlight_keys` 📋 P2)
  - **Reply Notifications (non-CRT):** `any` / `root` / `never`. — 📋 P3
  - **Auto-Responder (OOO):** Active toggle + message (max 200 chars); sets status to `ooo` and disables push/email. — 📋 P2
  - **Diagnostics:** Permission status banners + **Send test notification** button. — ✅ Shipped (`/notify` modal + `t` test)
- **Per-Channel Overrides (`channelMember.notify_props`):** Mute (`mark_unread: 'mention'`), ignore `@channel`/`@here`/`@all`, Desktop/Threads/Sound overrides (with live sound preview), Mobile overrides ("same as desktop" or independent), auto-follow all threads (`channel_auto_follow_threads`), per-section Reset to Default. — ✅ Shipped (`/notify channel [target]` / sidebar `n`; sound & reset 📋 P2)
- **Dispatch Pipeline:** Skips own posts (except webhooks), system posts, muted channels, DND/OOO, unfollowed CRT threads, and active focused channels; strips Markdown; generates localized fallbacks for images/voice/files; runs plugin hooks; routes to Desktop IPC or Web Notification API. — ✅ Shipped (hybrid `OSC 99`/`777`/`9` + `notify-rust` + `BEL` + `OSC 0`; OS DND detection 📋 P2)

---

## 14. User Settings & Preferences

kChat provides **two settings interfaces**: the quick **`RhsSettings` `[kChat]`** drawer (Display, Notifications, Shortcuts) and the full **`UserSettingsModal`** (Notifications, Display, Sidebar, Advanced, Plugins + Profile & Security, with *Admin Mode*).

- **Display (`display_settings` & `theme`):**
  - **Themes:** kChat presets (`ik` Light, `onyx` Dark, `auto`) + **Custom Theme** (24 color keys + JSON import/export). — ✅ Shipped (14 built-in dark/light + custom `.toml` themes + `NO_COLOR`)
  - Message density (`clean` / `compact` + `colorize_usernames`), image previews (`collapse_previews`), link previews (`link_previews`), one-click reactions (`one_click_reactions_enabled`), channel width (`full` / `centered`), 12h/24h clock (`use_military_time`), teammate name format (`username` / `nickname_full_name` / `full_name`), availability on posts (`availability_status_on_posts`), share last active (`show_last_active`), automatic/manual IANA timezone, CRT toggle (`collapsed_reply_threads`), click-to-reply (`click_to_reply`). — 📋 P3
  - **13 Official Locales:** `en`, `fr`, `it`, `es`, `de`, `pt`, `sv`, `pl`, `nl`, `el`, `no`, `da`, `fi`. — 🟡 Partial (`en`/`fr` ✅; additional locales 📋 P3)
- **Sidebar (`sidebar_settings`):** Separate `UNREADS` section (`show_unread_section` — ✅ Shipped via `u` / `/unreads [on|off]`), visible DM/GM cap (`limit_visible_dms_gms` — 📋 P3).
- **Advanced (`advanced_settings`):** `Ctrl+Enter` send (3 modes), post formatting, join/leave messages, unread scroll position (`start_from_left_off` / `start_from_newest`), server draft sync (`sync_drafts`), performance debugging toggles (disable plugins/telemetry/typing), account deactivation. — 📋 P3
- **Profile:** Full name, username, nickname, position, email (with verification), profile picture upload/reset, custom profile attributes (CPA). — 📋 P3
- **Security:** Password, **MFA** (setup/remove/reset), **Authorized OAuth 2.0 Apps**, **Personal Access Tokens** (create/enable/disable/revoke), sign-in method switch (Email ↔ SSO), **Access History** (`AccessHistoryModal`), and **Active Sessions** (`ActivityLogModal` with remote logout). — 📋 P3

---

## 15. kChat Exclusives: Calls/kMeet, AI/Euria, kDrive, kSuite & Quotas

### 15.1 Calls & kMeet `[kChat]`
- **Start & Join:** Channel header `MeetButton` (3s debounce, confirmation modal on large channels, blocked on archived channels or deactivated users), URL triggers (`?call` and `?cid=<id>` for cross-server handoff). — 🟡 Partial (`/meet` command + `kerm-meet` handoff + browser fallback ✅; large-channel confirmation 📋 P3 ([#216](https://github.com/skarab42/kerm/issues/216)))
- **Channel Behavior:** Public/Private channels launch directly; DM/GM channels open ringing/dialing UI (`kmeet_modal`) with incoming/outgoing ringtones, Accept/Decline/Cancel, "Occupied" snackbar (5s), auto-decline on offline, silent under DND. — 📋 P3 ([#216](https://github.com/skarab42/kerm/issues/216), real-time incoming call banner & Accept/Decline)
- **Launch Targets:** New browser tab (`?jwt=...#config...`), native Desktop windows (`>= 3.3.0`, `openCallDialing` + `openKmeetCallWindow`), or embedded iframe (`jitsiNodeAPI`). — ✅ Shipped (`kerm-meet` TUI handoff + clean browser fallback; native embed spike 📋 P3 ([#147](https://github.com/skarab42/kerm/issues/147)))
- **UI Indicators:** Active-call green banner (`ChannelCallToast` with live elapsed time & avatars), in-stream call cards (`calling`, `joined`, `ended`, `missed`, `declined` + Join/Callback buttons), audio/camera/screen-share status actions. — 📋 P3 ([#216](https://github.com/skarab42/kerm/issues/216), active-call banner & call cards)

### 15.2 AI / Euria `[kChat]`
- **Composer Rewrite Menu (`rewrite_menu`):** 6 presets (*Improve writing*, *Fix spelling and grammar*, *Shorten*, *Elaborate*, *Simplify*, *Summarize*) + **custom prompt**; "Thinking..." overlay, **Stop generating** (`AbortController`), **Discard** (restore original), and **Regenerate**. — 📋 P2
- **Post Actions:** **Summarize** post/thread (opens summary in RHS, optional postback) and **Translate** (`FeatureFlagTranslation`). — 📋 P2
- **Streaming LLM & Copilot:** Token streaming via `custom_mattermost-ai_postupdate` (live cursor, auto-closed code blocks), dedicated `euria` bot DM intro, and AI RHS panel (new chat, thread history, bot selector). — 📋 P2 (streaming) / 📋 P3 (AI RHS panel)

### 15.3 kDrive, kSuite & Quotas `[kChat]`
- **kDrive:** *Save to kDrive* (`save-to-drive` → toast with direct kDrive link) and *Upload from kDrive* (`select-from-drive-mail`, ~100 MB limit, uploads attachments or inserts share URLs at caret). — 📋 P3
- **kSuite Integration:** `@infomaniak/ksuite-bridge` (sidepanel mode, navigation/title/badge sync, close-sidepanel button), `<module-products-component>` app switcher, `<module-settings-component>`, `<module-news-component>`, system welcome quick-action buttons (`ik_welcome_buttons`), Redmine/Sentry bug reporting. — 📋 P3 *(Deferred — not prioritized for the current TUI milestone)*
- **Plan Quotas & Limits:** Tracks `storage`, `public_channels`, `private_channels`, `guests`, `pending_guests`, `members`, `messages.history`, `custom_emojis`, `incoming_webhooks`, `outgoing_webhooks`, `sidebar_categories`, `reminder_custom_date`, `scheduled_draft_custom_date`. Enforced via `409 quota-exceeded` + `quota_changed` WS event, limit modals (channels, guests, storage), history banner, 10-day snoozable storage banner, and inline `<wc-ksuite-pro-upgrade-tag/>` gates. — 🟡 Partial (`has_limitation` history banner, `sidebar_categories`, & `reminder_custom_date` via `/cloud/limits` ✅; `GET /api/v4/usage`, `quota_changed`, `409 quota-exceeded` feedback 📋 P2)

---

## 16. Integrations, Webhooks, Bots, Interactive Dialogs & Plugins

- **Backstage (`/:team/integrations`):** CRUD for **Incoming Webhooks**, **Outgoing Webhooks** (trigger words, token regen), **Slash Commands**, **OAuth 2.0 Apps** (+ Outgoing OAuth Connections), **Bot Accounts** (create/enable/disable/tokens/roles), and **Custom Emojis**. — 📋 P3 *(Deferred — not prioritized for the current TUI milestone)*
- **Interactive Dialogs (`open_dialog`):** Dynamic modals (`text`, `textarea`, `bool`, `radio`, `select` static or `users`/`channels` lookup), Markdown intro, validation, cancel notifications. — 📋 P3 ([#186](https://github.com/skarab42/kerm/issues/186))
- **Mattermost Apps Framework:** Dynamic bindings, `AppsForm` modals, `OK`/`ERROR`/`FORM`/`NAVIGATE` responses. — 📋 P3 ([#186](https://github.com/skarab42/kerm/issues/186))
- **Plugins & Marketplace:** Marketplace modal (All/Installed, search, install, statuses) and UI extension slots (`PostAction`, `FileUploadMethod`, `ChannelHeaderButton`, `Root`, `RightHandSidebarComponent`, `PostType`, `MainMenuAction`, `AppBar`). — 📋 P3 *(Deferred — not prioritized for the current TUI milestone)*

---

## 17. Activity, Insights, Analytics & Security/Audit

- **Activity & Insights (`My Insights` / `Team Insights`, `1d` / `7d` / `28d`):** Top Channels (chart + join modal), Top Threads, Top Reactions, Top DMs / New Team Members, Least Active Channels (quick actions). — 📋 P3
- **Admin Analytics:** Team statistics (seats, channels, posts/day, active/recent/new users) and System statistics (totals, DAU/MAU, sessions, files, charts, plugin stats). — 📋 P3
- **Security & Audit:** Access History table (last 200 user audits with IP/session) and Active Sessions manager (OS/device icon, last activity, technical details, remote session revocation). — 📋 P3

---

## 18. Keyboard Shortcuts

*(On macOS, `Ctrl` maps to `⌘` and `Alt` to `⌥`, unless noted. For `kerm-chat`'s configurable presets and custom `keymaps/*.toml`, see [`docs/keybindings.md`](../../keybindings.md).)*

| Category | Action | Official kChat Shortcut (Win/Linux) | Parity |
| --- | --- | --- | :-: |
| **General** | Open/close keyboard shortcuts modal | `Ctrl+/` | ✅ Shipped (`Ctrl+/` / `F1` / `?` / `/help`) |
| **Navigation** | Previous / Next channel (incl. static LHS pages) | `Alt+Up` / `Alt+Down` | ✅ Shipped *(channels only; intentional TUI choice)* |
| | Previous / Next unread channel | `Alt+Shift+Up` / `Alt+Shift+Down` | ✅ Shipped |
| | Previous / Next / Direct team (`1–9`, `0`) | `Ctrl+Alt+Up/Down` / `Ctrl+Alt+[0-9]` | 📋 P2 |
| | Quick Switcher | `Ctrl+K` | ✅ Shipped |
| | Open Direct Messages modal | `Ctrl+Shift+K` | ✅ Shipped (`Ctrl+Shift+K` / `/msg`) |
| | Open Settings (RHS) | `Ctrl+Shift+A` | 📋 P3 |
| | Recent Mentions (RHS) | `Ctrl+Shift+M` | ✅ Shipped (`Ctrl+Shift+M` / `/mentions`) |
| | Focus message input | `Ctrl+Shift+L` | ✅ Shipped (`Ctrl+Shift+L` / `Alt+3` / `i` / `Tab`) |
| | Toggle RHS · Expand/shrink RHS | `Ctrl+.` · `Ctrl+Shift+.` | 📋 P2 |
| | Toggle Channel Info RHS | `Ctrl+Alt+I` (macOS `⌘+Shift+I`) | ✅ Shipped (`Ctrl+Alt+I` / `Alt+i`) |
| | Toggle unread-only channel filter | `Ctrl+Shift+U` | ✅ Shipped |
| | Mark all messages as read | `Alt+Esc` | ✅ Shipped *(with confirmation modal)* |
| | Accessibility region navigation | `Ctrl+~` / `F6` (Desktop) / `Ctrl+F6` (Web) | ✅ Shipped (`Tab` / `Shift+Tab`) |
| **Messages** | Edit / Reply / React to latest post (empty input) | `Up` / `Shift+Up` / `Ctrl+Shift+\` | 🟡 Partial (`Ctrl+E` edits latest own post ✅; reply `t` & react `r` require selecting a post) |
| | Cycle sent message history | `Ctrl+Up` / `Ctrl+Down` | ✅ Shipped (`Up` / `Down`) |
| | Mark unread from post | `Alt+Click` on post | ✅ Shipped (`U` on selected post) |
| | Schedule post | `Shift+Alt+S` | ✅ Shipped (`Alt+Shift+S` / `Alt+s`) |
| **Formatting** | Bold · Italic · Link · Code · Strikethrough | `Ctrl+B` · `Ctrl+I` · `Ctrl+Alt+K` · `Ctrl+Alt+C` · `Shift+Alt+X` | ✅ Shipped (`Ctrl+Shift+X` strikethrough, [#297](https://github.com/skarab42/kerm/issues/297)) |
| | Ordered list · Unordered list · Blockquote | `Shift+Alt+7` · `Shift+Alt+8` · `Shift+Alt+9` | ✅ Shipped (`Alt+Shift+7/8/9`, [#297](https://github.com/skarab42/kerm/issues/297)) |
| | Toggle formatting bar · Markdown preview · Emoji/GIF picker | `Ctrl+Alt+T` · `Ctrl+Alt+P` (`⌘+Shift+P`) · `Ctrl+Shift+E` / `Ctrl+Alt+E` | 🟡 Partial (`Ctrl+Alt+P` live Markdown preview ✅ Shipped [#297](https://github.com/skarab42/kerm/issues/297); inline `:emoji:` autocomplete ✅; formatting bar ⚪ N/A; GIF picker 📋 P3) |
| | Paste plain text · New line | `Ctrl+Shift+V` · `Shift+Enter` | ✅ Shipped (`Shift+Enter`) |
| **Search & Files** | Search in current channel · Upload files | `Ctrl+F` (`Ctrl+Shift+F` web) · `Ctrl+U` | 🟡 Partial (`Ctrl+F` opens global workspace search, not pre-scoped to current channel; `/attach` & `Ctrl+V` clipboard PNG upload files, while `Ctrl+U` clears input) |
| **Calls** | Join · Mute · Raise hand · Share screen · Participants · Leave · Push-to-talk | `Ctrl+Alt+S` · `Ctrl+Shift+Space` · `Ctrl+Shift+Y` · `Ctrl+Shift+E` · `Alt+P` · `Ctrl+Shift+L` · Hold `Space` | 🟡 Partial (`kerm-meet` controls ✅; call shortcuts 📋 P2) |
| **Browser / App** | History Back / Forward · Zoom | `Alt+Left/Right` (`⌘+[/]`) · `Ctrl++/-` | 📋 P3 |

---

## 19. Desktop App Features (`desktop-kChat`)

*Long-term parity backlog (`📋 P3`) — Deferred, not prioritized for the current TUI milestone.*

- **Multi-Server & Views:** Vertical servers sidebar (avatars, unread/mention badges, drag-and-drop reorder, `1–9` shortcuts), add/edit/remove server modals with URL validation/ping, isolated `WebContentsView` per server/tab (history, `Ctrl+F` find, zoom, loading screen, plugin popups, welcome carousel). — 📋 P3
- **Native kMeet Call & Dialing Windows:**
  - **`CallDialingWindow`:** Frameless `alwaysOnTop` 280×230 popup with **OS DND awareness** (defers popup until main window focus for up to 30s then auto-declines, or shows silently if focused). — 📋 P3
  - **`KmeetCallWindow`:** Dedicated `JitsiMeetExternalAPI` window using `@infomaniak/jitsi-meet-electron-sdk` with **Screen Sharing** (PipeWire Wayland, macOS ScreenCapture permission check), **Always-on-Top PiP**, **Remote Draw / Annotation**, **Power Monitor**, and external link routing. — 📋 P3
- **OS Notifications, DND, Tray & Badges:**
  - Native notifications (click focuses and navigates to exact channel/team, Windows per-channel deduplication, custom sounds, taskbar flash, macOS Dock bounce, download/update notifications). — 🟡 Partial (native OS notifications ✅; clickable focus/tray/badges 📋 P3)
  - **Cross-Platform OS DND Detection:** `macos-notification-state` (macOS), `windows-focus-assist` (Windows), GNOME `gsettings` (Linux). — 📋 P2
  - **System Tray & Badges:** Themed tray icon (`use_system`/`light`/`dark`), quick-switch up to 9 servers, minimize-to-tray / start-minimized; badges (`1–99`, `99+`, `•`, `!`) via Windows canvas overlay, macOS Dock, and Linux Unity. — 📋 P3
- **Downloads Manager:** Persisted history (`downloads.json`), configurable location (Linux XDG / macOS security-scoped bookmarks), header dropdown with progress, open file/folder, cancel, clear, and app-update download progress. — 📋 P3
- **Security, Deep Links & Networking:** `kchat://` protocol handler (single-instance), external protocol confirmation dialog, OAuth token encryption via Electron `safeStorage`, self-signed certificate & trusted origin manager, OS permissions manager (camera/mic/screen/notifications), proxy support. — 🟡 Partial (OS keyring storage ✅; deep links & cert manager 📋 P3)
- **Updates, Spellchecker, Menus & Diagnostics:** Hourly auto-updater (`electron-updater`, 24h reminder), multi-language native spellchecker + context menu, native menus + Developer Mode toggles, Desktop settings (auto-launch, GPU acceleration, log level, Windows GPO `RegistryConfig`), **12-step Diagnostics Suite** (connectivity, redacted config dump, performance metrics, crash reports, auth), `UserActivityMonitor` (idle/lock/unlock), and Sentry crash reporting. — 🟡 Partial (SHA-256 self-updater ✅; spellchecker & diagnostics suite 📋 P3)
