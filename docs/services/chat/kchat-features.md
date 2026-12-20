# Infomaniak kChat Feature Reference (`webapp-kChat` & `desktop-kChat`)

Exhaustive feature catalog of the official Infomaniak kChat clients (`webapp-kChat` and `desktop-kChat`), maintained in-repo as a standalone parity reference for `kerm-chat`.

- Features tagged **`[kChat]`** are Infomaniak-specific additions or divergences from upstream Mattermost.
- Protocol wire quirks, deserialization rules, and `kerm-chat` HTTP/WS contracts live in [`api.md`](api.md).

---

## Overview

Infomaniak kChat is a Mattermost frontend fork (React/Redux WebApp + `Client4` + Electron Desktop app) running on a custom Infomaniak PHP/Laravel backend, with three major architectural divergences:

1. **Pusher v7 Real-Time Transport:** Uses `pusher-js` with `/broadcasting/auth` instead of Mattermost's native `/api/v4/websocket`. Event payloads arrive as native JSON objects (not double-stringified JSON) over `private-team.*`, `presence-user.*`, `presence-teamUser.*`, and `presence-channel.*` channels.
2. **Integrated kSuite Ecosystem:** Multi-server/organization workspaces (`/api/v4/servers`), native **kMeet** calls (`/api/v4/conferences`), **Euria AI** (rewrite, summarize, translate, streaming), **kDrive** (upload/download), **voice messages with automatic transcription**, **scheduled absences**, **mail attachments**, **post reminders with postpone**, **kSuite plan quotas** (`409 quota-exceeded` + `quota_changed`), and Infomaniak Web Components (`<wc-user-panel>`, `<module-kdrive-component>`, `<module-products-component>`, `<wc-mail-attachment>`, etc.).
3. **Electron Desktop Client (`desktop-kChat`):** Multi-server sidebar, native kMeet call and DND-aware dialing windows, downloads manager, OS-native badges/tray/DND detection, `kchat://` deep links, `safeStorage`-encrypted OAuth tokens, auto-updater, spellchecker, and 12-step diagnostics.

---

## 1. Real-Time Transport (Pusher v7) & Connection Lifecycle

### 1.1 Configuration & Channel Topology
- **Client:** `pusher-js` (`key: 'kchat-key'`, `cluster: 'mt1'`, `forceTLS: true`, `enabledTransports: ['ws', 'wss']`, `activityTimeout: 10000ms`, `pongTimeout: 5000ms`).
- **Channel Auth:** `POST /broadcasting/auth` (session cookie on Web; `Authorization: Bearer <IKToken>` on Desktop).
- **Echo Suppression:** On initial connect and every reconnect, sets `X-Socket-Id: <pusher_socket_id>` on all subsequent `Client4` HTTP requests so the backend excludes the sender from Pusher echoes.
- **Subscribed Channels:**
  1. `private-team.{teamId}` — team-wide events for the active workspace.
  2. `presence-user.{userId}` — global user events (numeric Infomaniak `user.user_id`) + outbound status client events.
  3. `presence-teamUser.{teamUserId}` — team-scoped user events (UUID `user.id`) + outbound `client-unread_channel`.
  4. `presence-channel.{channelId}` — active channel presence + `client-user_typing` / `client-user_recording`.
  5. **`threadPresenceChannel`** — dedicated `presence-channel.{threadChannelId}` subscription when an open RHS thread belongs to a different channel than the center pane.
  6. **Other Servers / Workspaces (`subscribeToOtherTeams`)** — for each non-active kSuite workspace:
     - `presence-teamUser.{userId}` → listens for `badge_updated`, `conference_added`, `conference_deleted`.
     - `private-team.{teamId}` → listens for `team_status_changed`.

### 1.2 Reconnection, Backoff & State Resync
- **Failure Tracking:** Increments `connectFailCount`; tears down presence channels on error; displays critical `WEBSOCKET_PORT_ERROR` banner after `7` consecutive failures.
- **Jittered Resubscription:** Waits random `0..2000ms` (`JITTER_RANGE`) after reconnect before resubscribing all channels; retries every `2000ms` on `pusher:subscription_error`.
- **Desktop Token Refresh:** On reconnect, checks token expiry, refreshes the OAuth token, and re-initializes Pusher with the new Bearer header.
- **Full Reconnect Resync:** Refreshes sidebar categories, all team channels, scheduled posts, scheduled absences, channel memberships, preferences, sidebar profiles, client config, posts since `mostRecentPost.create_at` + **`GET /channels/{id}/deleted_posts?since=`** `[kChat]`, statuses for visible users, team unreads, CRT threads since `last_reply_at`, modified users, `getMyKSuites()`, plugins, drafts, active `getMyMeets()`, and URL call params.
- **HTTP Retry / Backoff:** Exponential backoff with full jitter (`7` retries, `500ms` → `30s`, `×1.5`) on `getProfilesByIds`, `getProfilesInChannel`, `getRemoteUsers`, `getPostsUnread`, and `getPostsSince`.

### 1.3 Real-Time Event Catalog

#### Server → Client Events
| Domain | Event Names | Behavior |
| --- | --- | --- |
| **Posts & Acknowledgements** | `posted`, `ephemeral_message`, `post_edited`, `post_deleted`, `post_unread`, `post_acknowledgement_added`, `post_acknowledgement_removed`, `persistent_notification_triggered` | Debounced (`100ms`, immediate for first 4, batched up to 200) for `posted`/`ephemeral_message`; hydrates profiles/statuses/groups/polls; updates CRT & unread counters; fires persistent urgent notifications. |
| **Channels & Channel Groups** | `channel_created`, `channel_updated`, `channel_deleted`, `channel_restored`, `channel_converted`, `channel_member_updated`, `channel_scheme_updated`, `direct_added`, `group_added`, `multiple_channels_viewed`, `channel_group_added` `[kChat]`, `channel_group_removed` `[kChat]` | Sidebar sync, GM-to-private conversion, bulk mark-as-read, channel-linked group sync. |
| **Threads (CRT)** | `thread_updated`, `thread_follow_changed`, `thread_read_changed` | Auto-follow on reply, immediate server mark-read if thread is open and focused, unread counts per thread/channel/team. |
| **Users, Status & Typing** | `user_added`, `user_removed`, `user_updated`, `user_role_updated`, `user_activation_status_change`, `status_change`, `scheduled_absence_updated` `[kChat]`, `client-user_typing` `[kChat]`, `client-user_recording` `[kChat]` | Profiles, roles, presence, live scheduled absences, typing and voice-recording indicators. |
| **Reactions & Emojis** | `reaction_added`, `reaction_removed`, `emoji_added` | Reaction updates and lazy custom emoji loading. |
| **Drafts & Scheduled Posts** | `draft_created`, `draft_updated`, `draft_deleted`, `scheduled_post_created`, `scheduled_post_updated`, `scheduled_post_deleted` | Multi-device sync for drafts and scheduled posts. |
| **Calls / kMeet `[kChat]`** | `conference_added`, `conference_deleted`, `conference_user_connected`, `conference_user_disconnected`, `conference_user_denied` | Incoming call ringing (including cross-server), participant list updates, ringtone cancellation, 1:1 decline handling. |
| **AI / Euria `[kChat]`** | `custom_mattermost-ai_postupdate` | Token-by-token streaming (`control: 'start' \| 'end'`, `next`) with auto-closing fenced code blocks. |
| **Preferences & Categories** | `preference_changed`, `preferences_changed`, `preferences_deleted`, `sidebar_category_created`, `sidebar_category_updated`, `sidebar_category_deleted`, `sidebar_category_order_updated` | Live preference updates, DM/GM visibility, sidebar category structure/order, and usage refresh. |
| **Teams & Multi-kSuite** | `added_to_team`, `leave_team`, `update_team`, `update_team_scheme`, `delete_team`, `memberrole_updated`, `ksuite_added` `[kChat]`, `ksuite_deleted` `[kChat]`, `badge_updated` `[kChat]`, `team_status_changed` `[kChat]` | Team lifecycle, Desktop `update-teams` sync, cross-server badges and status updates. |
| **Groups, Roles & CPA** | `received_group`, `group_member_add`, `group_member_deleted`, `received_group_associated_to_team`, `received_group_not_associated_to_team`, `received_group_associated_to_channel`, `received_group_not_associated_to_channel`, `role_added`, `role_removed`, `role_updated`, `custom_profile_attributes_field_{created,updated,deleted}`, `custom_profile_attributes_values_updated` | Custom/LDAP groups, role definitions, custom profile attributes. |
| **Plugins, Apps & Dialogs** | `plugin_enabled`, `plugin_disabled`, `plugin_statuses_changed`, `custom_com.mattermost.apps_{refresh_bindings,plugin_enabled,plugin_disabled}`, `open_dialog` | Dynamic plugin lifecycle, Apps bindings refresh, interactive dialog trigger. |
| **System & Quotas** | `hello`, `config_changed`, `license_changed`, `quota_changed` `[kChat]`, `cloud_payment_status_updated`, `cloud_subscription_changed`, `hosted_customer_signup_progress_updated`, `first_admin_visit_marketplace_status_received` | Client config/canary flags, live quota updates (`public_channels`, `private_channels`, `guests`, `pending_guests`, `members`, `incoming_webhooks`, `outgoing_webhooks`, `custom_emojis`). |

#### Client → Server Pusher Client Events
- `client-user_typing` (on `presence-channel.{id}`): `{channel_id, parent_id, user_id}`
- `client-user_recording` `[kChat]` (on `presence-channel.{id}`): `{channel_id, parent_id, user_id}`
- `client-user_update_active_status` (on `presence-user.{id}`): `{user_is_active, manual}`
- `client-get_statuses` & `client-get_statuses_by_ids` (on `presence-user.{id}`)
- `client-unread_channel` `[kChat]` (on `presence-teamUser.{id}`): `{unreadMessagesCount, serverId}`

---

## 2. REST API (`Client4`)

### 2.1 Headers & Response Conventions
- **Headers:** `Authorization: Bearer`, `X-XSRF-Token`, `X-CSRF-Token`, `X-Requested-With: XMLHttpRequest`, `Webapp-Version`, `X-Socket-Id`, `Connection-Id` (drafts, scheduled posts, `restorePostVersion`), `Desktop-Version` (conferences).
- **Special Status Handling:** `401` with `data.result === 'redirect'` triggers logout; `409` with `data.id === 'quota-exceeded'` opens the kSuite upgrade dialog.
- **Content Types:** `application/json`, `application/x-ndjson`, and GraphQL (`POST /api/v5/graphql`).

### 2.2 Infomaniak / kChat-Specific Endpoints `[kChat]`
| Domain | Method & Path | `Client4` Method |
| --- | --- | --- |
| **Multi-Server / kSuite** | `GET /api/v4/servers`, `GET /api/v4/users/me/servers?user=true&status=true`, `POST https://{customUrl}.{baseDomain}/api/v4/users/ids` | `getTeams`, `getMyKSuites`, `getRemoteUsers` |
| **Desktop OAuth & Keepalive** | `GET /api/v4/desktop-login?challenge=`, `POST/DELETE {loginUrl}token`, `GET /api/v4/keepalive` | `getIKLogin`, `getIKLoginToken`, `refreshIKLoginToken`, `revokeIKLoginToken`, `keepAlive` |
| **kMeet / Conferences** | `GET/POST /api/v4/conferences`, `POST /api/v4/conferences/{id}/{answer,decline,cancel}` | `getMeets`, `startMeet`, `acceptIncomingMeetCall`, `declineIncomingMeetCall`, `cancelMeet` |
| **kDrive** | `POST /api/v4/files/{id}/drive/upload`, `POST /api/v4/files/drive/download` | `uploadToKdrive`, `downloadFromKdrive` |
| **AI / Euria** | `POST /api/v4/posts/{id}/{summarize,translate,stop,regenerate,postback_summary}`, `POST /api/v4/posts/rewrite` | `doSummarize`, `translatePost`, `doStopGenerating`, `doRegenerate`, `doPostbackSummary`, `getAIRewrittenMessage` |
| **Polls** | `GET /api/v4/polls/{pollId}` | `getPollMetadata` |
| **Post Reminders** | `POST/DELETE /api/v4/users/{uid}/posts/{pid}/reminder` | `addPostReminder`, `markPostReminderAsDone` |
| **Scheduled Drafts & Posts** | `PUT/DELETE /api/v4/drafts/{id}`, `POST /api/v4/posts/schedule`, `GET /api/v4/posts/scheduled/team/{tid}`, `PUT/DELETE /api/v4/posts/schedule/{id}` | `updateScheduledDraft`, `deleteScheduledDraft`, `createScheduledPost`, `getScheduledPosts`, `updateScheduledPost`, `deleteScheduledPost` |
| **Deleted Posts & Edit History** | `GET /api/v4/channels/{cid}/deleted_posts?since=`, `GET /api/v4/posts/{pid}/edit_history`, `POST /api/v4/posts/{pid}/restore/{vid}`, `GET /api/v4/posts/{pid}/info` | `getDeletedPostsIds`, `getPostEditHistory`, `restorePostVersion`, `getPostInfo` |
| **Guests & Invitations** | `GET /api/v4/channels/{cid}/members/{list_guest,pending_guest}`, `POST /api/v4/channels/{cid}/members/invite`, `DELETE /api/v4/teams/invites/email` (body `{id}`) | `getChannelGuestMembers`, `getChannelPendingGuests`, `notifyMember`, `cancelPendingGuestInvite` |
| **Bulk Read** | `POST /api/v4/channels/members/me/mark_read` | `readMultipleChannels` |
| **Channel Groups (quirk)** | `GET /api/v4/channels/{cid}/groups` (returns `Group[]` directly instead of `{groups, total_group_count}`) | `getGroupsAssociatedToChannel` |
| **Scheduled Absences** | `GET /api/v4/teams/{tid}/members?page=N&per_page=200&status=1` (`member.scheduled_absence` inline) | `getTeamMembers` |
| **Usage & Image Proxy** | `GET /api/v4/usage`, `GET /api/v4/image?url=` | `getUsage`, external image proxy |

### 2.3 Standard Mattermost v4 Endpoint Families Present
- **Users & Auth:** Profiles CRUD/search/autocomplete, presence & custom status, avatars, login/logout/OAuth/MFA/sessions/personal access tokens/audits/ToS.
- **Teams:** CRUD, icons, stats, members/roles, email & guest invites, unreads.
- **Channels & Categories:** Public/private/DM/GM CRUD, search/autocomplete, archive/unarchive, privacy toggle, GM-to-private conversion, members/roles/`notify_props`/view, sidebar categories & order.
- **Posts, Threads, Reactions, Acknowledgements, Drafts:** CRUD, pagination (`since`/`before`/`after`/`unread`), pin/unpin, flagged, move thread, set unread, search, CRT threads (list/read/unread/follow), reactions, `ack`, drafts.
- **Files:** Upload, download/thumbnail/preview/info/public link, file search.
- **Preferences, Custom Emojis, Bots, Roles, Schemes, Groups, Integrations (webhooks, slash commands, OAuth apps, dialogs, Apps Framework, plugins, marketplace), Remote Clusters/Shared Channels, CPA, Insights, Reports, Data Retention, Jobs, Cloud/Usage/Limits, Admin/System.**

---

## 3. Messaging, Composer & Editor

### 3.1 Advanced Text Editor (`advanced_text_editor`)
- Unified composer across center channel (`post_textbox`), RHS thread replies (`reply_textbox`), inline edit (`edit_textbox`), and scheduled post editing.
- **Formatting Toolbar** (collapsible per context, persisted in preferences, responsive overflow via `ResizeObserver`):
  - **9 Markdown controls:** Bold (`**`), Italic (`*`), Strikethrough (`~~`), Heading (`### `), Link (`[text](url)`), Code (inline/fenced), Blockquote (`> `), Unordered list (`- `), Ordered list (`1. `, auto-incremented).
  - **Additional controls:** Message Priority picker, Poll button (`/poll`, hidden in RHS replies), **Euria AI Rewrite** `[kChat]` (pinned), plugin toolbar buttons.
  - **Live Markdown Preview:** Toggled via toolbar button or `Ctrl+Alt+P` / `Cmd+Shift+P`.
- **Keyboard Ergonomics:** Send on `Enter` or `Ctrl/Cmd+Enter` (3 modes, including code-block-only mode that auto-closes open triple-backtick fences), `Up` on empty input → edit latest editable post, `Shift+Up` → reply to latest post in RHS, `Ctrl/Cmd+Up/Down` → cycle sent message history, `Ctrl/Cmd+Shift+\` → open reaction picker on latest post, `Esc` → cancel edit/blur, clearing text in edit mode → opens `DeletePostModal`.
- **Smart Paste:** Pasting a URL over selected text wraps it as `[selection](url)`; pasting GitHub code tables wraps in a fenced code block; pasting HTML tables/links (≤ 1 MiB) converts to Markdown via `turndownService`; `Ctrl/Cmd+Shift+V` pastes plain text; pasting images/files uploads directly as attachments.
- **Validation & Confirmations:** Enforces `MaxPostSize`, opens `NotifyConfirmModal` when mentioning `@all`/`@channel`/`@here` or user groups above `NOTIFY_ALL_MEMBERS` (showing member count and timezone count), and shows an ephemeral warning when mentioning non-members in a private channel.
- **Input Guards & Context Indicators:**
  - **`IkChannelInputGuard` `[kChat]`:** Hides composer for non-members of private channels; renders `BannerJoinChannel` ("Join channel") when previewing an unjoined public channel.
  - Read-only channel enforcement (`!CREATE_POST`) and shared DM/GM guards.
  - **`PostBoxIndicator`:** Teammate local time in DMs (`RemoteUserHour`), scheduled posts banner for current channel/thread, and **`AbsenceIndicator` `[kChat]`** (ongoing/upcoming scheduled absence in DMs with live boundary timers).

### 3.2 Autocomplete (`components/suggestion/`)
- `@`: Users (Unicode-normalized matching across username, first/last name, nickname, channel members + non-members), custom/LDAP user groups, special mentions (`@here`, `@channel`, `@all`).
- `~`: Joined and server-searched public/private channels (ignores `~~` strikethrough).
- `:`: System and custom emojis (min 2 chars, respects skin tone and recents; also active after `+`/`-` for `+:emoji:` / `-:emoji:` reactions).
- `/`: Server slash commands + Mattermost Apps command parser with argument hints.

### 3.3 Markdown, Code & LaTeX Rendering
- Full GFM, autolinks, hashtags, channel links, user/group mentions, passive keyword highlighting (`highlight_keys`), system/custom emojis, image proxy.
- **Code Blocks:** Async Highlight.js syntax highlighting, language header, line numbers, one-click Copy button, search-term overlay highlighting, `html` forced to `xml` (XSS mitigation).
- **LaTeX:** Lazy-loaded KaTeX for block math (`LatexBlock`) and inline math (`$...$`, `LatexInline`), falling back to `latex` code blocks when disabled.

---

## 4. Special Post Types & Post Actions

| Feature | Details |
| --- | --- |
| **Priority, Acknowledgements & Persistent Notifications** | Priority levels: `Standard`, `Important`, `Urgent`. **Request Acknowledgement** adds an interactive `Acknowledge` button, counter, and hover popover with user list/timestamps (un-acknowledge allowed within 5 minutes). **Persistent Notifications** (for `Urgent` posts) repeatedly notify recipients until acknowledged or replied to. |
| **Polls (`post_poll`)** | Center-channel toolbar button invokes `/poll`; metadata loaded via `GET /api/v4/polls/{id}`. |
| **Scheduled Posts (`schedule_post`)** | Split send button dropdown: *Tomorrow 8:00 AM* (handles midnight–8 AM ambiguity), *Next Monday 8:00 AM*, recently used custom date, and *Custom date & time* modal (displays teammate's local time in DMs; kSuite quota-gated). Managed in Drafts → **Scheduled** tab (inline edit, reschedule, send now, copy text, delete, delivery error badges). |
| **Drafts (`drafts`)** | Debounced auto-save + server sync per channel/thread. Global Drafts page (`/:team/drafts`) with **Drafts** and **Scheduled** tabs, count badges, filters, validation errors, and edit/schedule/send/delete actions. |
| **Post Reminders `[kChat]`** | Dot-menu presets: `30 mins`, `1 hour`, `2 hours`, `Tomorrow` (8:00 AM), `Monday` (8:00 AM), `Custom` (kSuite quota-gated). Reminder bot posts include **`IkPostponeReminderButtons`** ("Mark as done" + "Postpone" dropdown) and interactive ephemeral `ReminderList`. |
| **Post Edit History & Restore** | RHS panel listing all historical revisions (`getPostEditHistory`) with one-click version restore (`restorePostVersion`). |
| **Forward Post (`forward_post_modal`)** | Dot-menu shortcut `Shift+F` (non-system posts outside DM/GM): channel/DM picker, optional comment, live preview, and privacy restriction banner for private channel posts. |
| **Move Thread (`move_thread_modal`)** | Dot-menu shortcut `W`: moves an entire thread to another public/private channel (`moveThread`), emitting `WRANGLER` system posts. |
| **Hover Bar & Dot Menu (`dot_menu`)** | Hover bar: 1–3 quick reactions, add reaction, save, reply, plugin/actions menus. Dot menu (single-key shortcuts when open): Reply (`R`), Forward (`Shift+F`), Follow/Unfollow (`F`), Mark unread (`U`), Remind submenu, Save (`S`), Pin (`P`), **AI Summarize** `[kChat]`, **Translate** `[kChat]`, Copy link (`K`), Copy text (`C`), Copy ID, **Download all as ZIP** (`>1` file), Move thread (`W`), Edit (`E`, respects `postEditTimeLimit`), Delete (`Delete`). |
| **Attachments & Special Post Types** | Slack-style message attachments with interactive buttons/selects, Apps Embedded Bindings, **RHS Info Cards** (`post.props.card`), **Permalink previews**, **Mail Attachments `[kChat]`** (`POST_TYPES.MAIL_ATTACHMENT` → `<wc-mail-attachment>`), **kMeet Call Cards `[kChat]`** (`POST_TYPES.CALL`), **Voice Messages `[kChat]`** (`POST_TYPES.VOICE`), and system messages (join/leave/add/remove, header/purpose, archive/unarchive, privacy change, GM conversion, `/me`, `WRANGLER`, `REMINDER`). |

---

## 5. Reactions, Emojis & GIFs

- **Reactions:** Click-to-toggle, `UniqueEmojiReactionLimitPerPost` enforcement (`ReactionLimitReachedModal`), **text shortcuts** `+:emoji:` / `-:emoji:` targeting the latest interactable post, and **one-click quick reactions** on hover (3 recent emojis in center channel, 1 in narrow RHS).
- **Emoji Picker:** Virtualized grid (`react-window`), keyboard navigation, instant search + server custom-emoji search, persisted **skin tone selector** (`emoji--emoji_skintone`), **recent emojis** (up to 27 weighted by `usageCount`), lazy custom emoji loading, and "Add Custom Emoji" link.
- **GIF Picker:** Tabbed alongside Emoji Picker, powered by **Giphy** (Trending default + Search, 2-column grid, 10 items/page); inserts `![alt](fixed_height_url)`.

---

## 6. Threads (Collapsed Reply Threads — CRT)

- **Global Threads View (`/:team/threads/:threadId?`):**
  - Split virtualized `ThreadList` (infinite scroll) + `ThreadPane` (`ThreadViewer`).
  - **Followed threads** vs **Unreads** tabs (with unread indicator), `Up`/`Down` keyboard navigation, **Mark all as read** (with confirmation modal).
  - Per-thread menu: Follow/Unfollow, Open in channel, Mark read/unread, **AI Summarize** `[kChat]`, Save/Unsave, Copy link.
- **In-Channel Thread Footer (`thread_footer`):** Unread dot, stacked participant avatars, reply count button, inline **Follow/Following** toggle, relative last-reply timestamp.
- **RHS Thread (`rhs_thread`):** Virtualized replies, root post divider, inline composer, header follow toggle, expand/collapse RHS; marking a post unread under CRT auto-follows the thread.
- **Navigation & Banners:** Permalink view (`/:team/pl/:postId`) with highlight, `NewRepliesBanner` ("Jump to new messages"), and `ScrollToBottomToast` ("Jump to recents").

---

## 7. Voice Messages, Files, Media & Embeds

### 7.1 Voice Messages `[kChat]` (`components/voice/`, `use_voice_message.tsx`)
- **Recording:** Composer microphone button (mutually exclusive with text and regular attachments), live `<canvas>` waveform, `M:SS` timer, max duration auto-stop, `Enter` to finish, `client-user_recording` WebSocket event, dedicated upload progress and error states.
- **Playback & Transcription:** **WaveSurfer** waveform player with play/pause, elapsed/duration, **playback speed toggle `1x` → `2x` → `3x`** (persisted in `localStorage`), direct download, collapsible player ("Listen to the message"), and **automatic audio transcription** (`metadata.files[0].transcript.text`, loading spinner while processing, 300-char truncation with *Show more / Show less*).

### 7.2 Files & Previews
- **Upload:** Paperclip menu (local device + plugins including **kDrive** `[kChat]`), scoped drag-and-drop overlays (`center`, `RHS`, `thread`, `edit_post`), clipboard paste, `Ctrl/Cmd+U`. Validates count/size/empty files, tracks per-file XHR progress, supports removal/cancellation and editing attachments on existing posts.
- **Preview Modal (`file_preview_modal`)** (`Left`/`Right` gallery navigation):
  - **Images** (zoom in/out/reset), **PDFs** (zoom + direct **Print** via iframe), **Audio & Video**, **Code / Text** (syntax highlighting + Copy content), **Office Documents via OnlyOffice `[kChat]`** (`OnlyofficePreview`), **Archived / Generic** + plugin previews.
- **Attachment Actions:** Single download, **Download all as ZIP** (posts with `>1` file), **Public link**, **Save to kDrive `[kChat]`**.
- **Rich Embeds:** **YouTube** (timestamp support, thumbnail + lazy sandboxed iframe, collapsible), **OpenGraph** link cards (collapsible, `/collapse` & `/expand`), **External/Markdown images** (proxy + per-image collapse + `SingleImageView`).

---

## 8. Slash Commands (`/`)

- **Client-Handled (`actions/command.ts`):** `/search <term>`, `/shortcuts`, `/leave` (blocked inside reply threads), `/settings`, `/marketplace`, `/collapse` & `/expand` (local reset + server persistence), `/logout`.
- **Composer-Intercepted (`use_submit.tsx`):** `/online`, `/away`, `/dnd`, `/offline` (opens `ResetStatusModal` if currently `ooo`), `/header` (no args → opens modal), `/purpose` (no args, non-DM/GM → opens modal).
- **UI / Plugin / Apps Flows:** `/poll` (Poll toolbar button), **Mattermost Apps** commands (`OK`/`FORM`/`NAVIGATE`), and plugin `runSlashCommandWillBePostedHooks` (e.g., `/call start`).
- **Server-Executed Fallback (`Client4.executeCommand`):** All other commands (`/me`, `/shrug`, `/echo`, `/invite`, `/kick`, `/remove`, `/join`, `/open`, `/mute`, `/msg`, `/groupmsg`, `/rename`, `/code`, `/help`, `/status`, `/remind`, `/kmeet`, etc.), supporting `trigger_id` (Interactive Dialogs), `goto_location`, and second-submit plain-text fallback (`ignoreSlash: true`).

---

## 9. Channels, DMs/GMs, Categories, Sidebar & Navigation

### 9.1 Sidebar, Categories & Navigation
- **Resizable LHS & RHS** with magnetic snapping; static LHS pages (**Global Threads**, **Drafts**, **Activity & Insights**) included in `Alt+Up/Down` navigation.
- **Categories:** `FAVORITES`, `CHANNELS`, `DIRECT_MESSAGES`, `CUSTOM`, plus optional `UNREADS` section. Create/rename/delete custom categories (kSuite `sidebar_categories` quota-gated `[kChat]`), collapse/expand, mute category, and **Mark Category as Read `[kChat]`** (`readMultipleChannels` + confirmation modal).
- **Sorting & Filters:** *Manual*, *Alphabetical*, *Recent Activity*; DM/GM visible limit (`10`/`15`/`20`/`40`/`All`); **Unread-only filter** (`Ctrl+Shift+U`); floating top/bottom off-screen unread indicators with spring-animated scroll.
- **Drag-and-Drop & Multi-Select:** Reorder categories and move single or multi-selected channels (`Move to…` submenu or drag-and-drop with DM/channel drop guards), `Esc` to clear selection.
- **Quick Switcher (`Ctrl+K` / `Cmd+K`):** Searches joined channels, DMs/GMs, and unjoined public channels (auto-joins on selection).
- **Multi-Server & Multi-Team:** **`SwitchServer` `[kChat]`** (web dropdown listing all kSuite organizations with live unread/mention badges) + `TeamSidebar` (drag-and-drop reorder, urgent indicators, `1–9` shortcut overlay on `Ctrl+Alt` hold).
- **Global Header & App Bar:** Global search, Recent Mentions, Saved Posts, RHS Settings button, Infomaniak Web Components (`<module-news-component>`, `<module-products-component>`, `<wc-user-panel>`, `<wc-mev-event-crud-modal-view>`), and plugin App Bar rail.

### 9.2 Channel Lifecycle & DMs/GMs
- **Creation & Discovery:** Public/private channels (with kSuite quota indicators `[kChat]`), `BrowseChannels` directory (All/Public/Private/Archived filters, hide joined, member counts), and **Public Channel Preview Mode `[kChat]`** (`previewChannel` without joining + "Join channel" banner).
- **Channel Management:** Favorite, Mute, Notification Preferences, Rename, Edit Header/Purpose, **Bidirectional Public ↔ Private Conversion `[kChat]`** (quota-gated), Archive/Unarchive, Copy Link, Pinned Posts, Channel Files.
- **Channel Info & Members RHS:** Info panel + Members panel grouped into **CHANNEL ADMINS**, **TEAMS (linked groups) `[kChat]`**, **MEMBERS**, and **PENDING INVITATIONS `[kChat]`** (hidden from guests), with search (`>= 20` members), pagination, role management, and removal.
- **Infomaniak Leave & Removal Guards `[kChat]`:**
  - **Group-Linked Block (`IkLeaveChannelGroupBlockedModal` / `IkMemberInGroupModal`):** Prevents leaving or removing a member who belongs to a group ("team") linked to the channel.
  - **Private Channel Guard (`IkLeaveChannelModal`):** `MUST_TRANSFER` (last admin must promote another active non-guest/non-bot member), `MUST_BLOCK` (last member prompted to archive), `ADMIN_WARNING`.
- **DMs & GMs:** Open/create (`Ctrl+Shift+K`, searches users + existing GMs), **max 8 participants** (`MAX_USERS_IN_GM`), **Self-DM** personal notes (`{name} (you)`), read-only history for deactivated users, close/hide conversation, **Convert GM to Private Channel** (always targets current team on kChat; forbidden for guests).

---

## 10. Teams, User Groups (`@group`), Guests & Profiles

- **Teams:** Multi-step creation, team directory, members/roles, leave team, invitation modal (invite members or guests up to 10 per batch, regenerable invite link, guest quota tracking `[kChat]`).
- **User Groups:** Custom `@group` creation and membership management, plus channel-linked groups ("TEAMS").
- **Guests:** `GuestTag` badges, **`GuestBanner` & `GuestListPopover` `[kChat]`** (conversation banner + external users list), **`PendingGuestsDropdown` `[kChat]`** (cancel single or multi-channel pending guest invites), and restrictions (cannot leave via header menu, cannot convert GM→Private, excluded from admin transfer, dedicated onboarding tour).
- **Profiles & Account Menu:** Profile popover with avatar, presence + **scheduled absence `[kChat]`**, last active, full name/username/role/email, custom status, timezone, CPA fields, quick actions (**Message**, **Add to Channel**, **Call**). Account menu replaced by **`<wc-user-panel>` `[kChat]`** on kSuite.

---

## 11. Search & Filtering

- **Modes:** **Messages**, **Files**, and plugin search tabs; **Cross-team selector** (`All teams` strips `in:`/`from:` with reset notice).
- **Search Operators (with autocomplete):**
  - `from:` (users), `in:` / `channel:` (channels; `@` filters to DM/GM), `on:` / `before:` / `after:` (interactive calendar picker), `ext:` (files only; 9 presets + all known extensions), `-term` (exclusion), `"exact phrase"`, `*` (wildcard).
- **File Type Filter Menu (File Search & Channel Files):** `all`, `documents`, `spreadsheets`, `presentations`, `code`, `images`, `audio`, `video`.
- **Pagination & Actions:** Parallel message + file search (`20`/page, infinite scroll + page 1 prefetch), permalink jump, file preview/download/copy link, kSuite history limit banners.
- **Dedicated RHS Views:** **Recent Mentions** (`Ctrl+Shift+M`), **Saved / Flagged Posts** (`flagged_post`), **Pinned Posts** (per channel), **Channel Files**.

---

## 12. Presence, Custom Status, DND & Scheduled Absences

- **Presence States:** `online`, `away`, `dnd`, `offline`, `ooo` (auto-responder), **`absence` `[kChat]`** (scheduled absence).
- **Polling & Reset:** Batched status polling for visible authors + open DMs; `ResetStatusModal` on return if status is manual or `ooo` (with "Do not ask me again").
- **Do Not Disturb (DND):** Presets *Don't clear*, *30 mins*, *1 hour*, *2 hours*, *Tomorrow 9:00 AM*, *Custom date & time* (15-min increments) + inline `DndBanner` in conversations.
- **Custom Status:** Emoji + text (max 100 chars), 5 default suggestions (*In a meeting*, *Out for lunch*, *Out sick*, *Working from home*, *On a vacation*), recent custom statuses (reusable/removable), expiry presets (*Don't clear*, *30 mins*, *1 hour*, *4 hours*, *Today*, *This week*, *Custom date & time*).
- **Scheduled Absences `[kChat]`:** Loaded via `getTeamMembers(..., {status: '1'})` + real-time `scheduled_absence_updated`; shown in DM composer (`AbsenceIndicator` with live boundary timers), headers, member lists, popovers, switcher, and forward modal; managed via **`<wc-mev-event-crud-modal-view standalone="absence">`**.
- **Live Indicators:** Typing (`is typing...`), voice recording (`is recording...` `[kChat]`), unread/mention badges (document title, dynamic favicons, Desktop & kSuite iframe bridge sync).

---

## 13. Notifications

- **Global Settings (`user.notify_props` + preferences):**
  - **Desktop:** `all` / `mention` / `none` + `desktop_threads` (`all`/`mention` under CRT).
  - **Mobile Push:** Independent `push`, `push_threads`, and `push_status` (`online`/`away`/`offline`).
  - **Sounds:** Desktop toggle + 6 sounds (`Bing`, `Crackle`, `Down`, `Hello`, `Ripple`, `Upstairs`) + call sounds (`Ring`, `OutgoingRing`, `Dynamic`, `Calm`, `Urgent`, `Cheerful`).
  - **Email:** Toggle + `email_threads` + interval (Modal: 30s / 15m / 1h / Never; **kChat RHS `[kChat]`**: *Once a day* 06:00–08:00 or *Once a week* Monday 06:00–08:00 or *Never*).
  - **Keywords:** Case-sensitive first name, custom `mention_keys`, channel-wide mentions (`@channel`/`@all`/`@here`), and passive **`highlight_keys`** (highlight without notification).
  - **Reply Notifications (non-CRT):** `any` / `root` / `never`.
  - **Auto-Responder (OOO):** Active toggle + message (max 200 chars); sets status to `ooo` and disables push/email.
  - **Diagnostics:** Permission status banners + **Send test notification** button.
- **Per-Channel Overrides (`channelMember.notify_props`):** Mute (`mark_unread: 'mention'`), ignore `@channel`/`@here`/`@all`, Desktop/Threads/Sound overrides (with live sound preview), Mobile overrides ("same as desktop" or independent), auto-follow all threads (`channel_auto_follow_threads`), per-section Reset to Default.
- **Dispatch Pipeline:** Skips own posts (except webhooks), system posts, muted channels, DND/OOO, unfollowed CRT threads, and active focused channels; strips Markdown; generates localized fallbacks for images/voice/files; runs plugin hooks; routes to Desktop IPC or Web Notification API.

---

## 14. User Settings & Preferences

kChat provides **two settings interfaces**: the quick **`RhsSettings` `[kChat]`** drawer (Display, Notifications, Shortcuts) and the full **`UserSettingsModal`** (Notifications, Display, Sidebar, Advanced, Plugins + Profile & Security, with *Admin Mode*).

- **Display (`display_settings` & `theme`):**
  - **Themes:** kChat presets (`ik` Light, `onyx` Dark, `auto`) + **Custom Theme** (24 color keys + JSON import/export).
  - Message density (`clean` / `compact` + `colorize_usernames`), image previews (`collapse_previews`), link previews (`link_previews`), one-click reactions (`one_click_reactions_enabled`), channel width (`full` / `centered`), 12h/24h clock (`use_military_time`), teammate name format (`username` / `nickname_full_name` / `full_name`), availability on posts (`availability_status_on_posts`), share last active (`show_last_active`), automatic/manual IANA timezone, CRT toggle (`collapsed_reply_threads`), click-to-reply (`click_to_reply`).
  - **13 Official Locales:** `en`, `fr`, `it`, `es`, `de`, `pt`, `sv`, `pl`, `nl`, `el`, `no`, `da`, `fi`.
- **Sidebar (`sidebar_settings`):** Separate `UNREADS` section (`show_unread_section`), visible DM/GM cap (`limit_visible_dms_gms`).
- **Advanced (`advanced_settings`):** `Ctrl+Enter` send (3 modes), post formatting, join/leave messages, unread scroll position (`start_from_left_off` / `start_from_newest`), server draft sync (`sync_drafts`), performance debugging toggles (disable plugins/telemetry/typing), account deactivation.
- **Profile:** Full name, username, nickname, position, email (with verification), profile picture upload/reset, custom profile attributes (CPA).
- **Security:** Password, **MFA** (setup/remove/reset), **Authorized OAuth 2.0 Apps**, **Personal Access Tokens** (create/enable/disable/revoke), sign-in method switch (Email ↔ SSO), **Access History** (`AccessHistoryModal`), and **Active Sessions** (`ActivityLogModal` with remote logout).

---

## 15. kChat Exclusives: Calls/kMeet, AI/Euria, kDrive, kSuite & Quotas

### 15.1 Calls & kMeet `[kChat]`
- **Start & Join:** Channel header `MeetButton` (3s debounce, confirmation modal on large channels, blocked on archived channels or deactivated users), URL triggers (`?call` and `?cid=<id>` for cross-server handoff).
- **Channel Behavior:** Public/Private channels launch directly; DM/GM channels open ringing/dialing UI (`kmeet_modal`) with incoming/outgoing ringtones, Accept/Decline/Cancel, "Occupied" snackbar (5s), auto-decline on offline, silent under DND.
- **Launch Targets:** New browser tab (`?jwt=...#config...`), native Desktop windows (`>= 3.3.0`, `openCallDialing` + `openKmeetCallWindow`), or embedded iframe (`jitsiNodeAPI`).
- **UI Indicators:** Active-call green banner (`ChannelCallToast` with live elapsed time & avatars), in-stream call cards (`calling`, `joined`, `ended`, `missed`, `declined` + Join/Callback buttons), audio/camera/screen-share status actions.

### 15.2 AI / Euria `[kChat]`
- **Composer Rewrite Menu (`rewrite_menu`):** 6 presets (*Improve writing*, *Fix spelling and grammar*, *Shorten*, *Elaborate*, *Simplify*, *Summarize*) + **custom prompt**; "Thinking..." overlay, **Stop generating** (`AbortController`), **Discard** (restore original), and **Regenerate**.
- **Post Actions:** **Summarize** post/thread (opens summary in RHS, optional postback) and **Translate** (`FeatureFlagTranslation`).
- **Streaming LLM & Copilot:** Token streaming via `custom_mattermost-ai_postupdate` (live cursor, auto-closed code blocks), dedicated `euria` bot DM intro, and AI RHS panel (new chat, thread history, bot selector).

### 15.3 kDrive, kSuite & Quotas `[kChat]`
- **kDrive:** *Save to kDrive* (`save-to-drive` → toast with direct kDrive link) and *Upload from kDrive* (`select-from-drive-mail`, ~100 MB limit, uploads attachments or inserts share URLs at caret).
- **kSuite Integration:** `@infomaniak/ksuite-bridge` (sidepanel mode, navigation/title/badge sync, close-sidepanel button), `<module-products-component>` app switcher, `<module-settings-component>`, `<module-news-component>`, system welcome quick-action buttons (`ik_welcome_buttons`), Redmine/Sentry bug reporting.
- **Plan Quotas & Limits:** Tracks `storage`, `public_channels`, `private_channels`, `guests`, `pending_guests`, `members`, `messages.history`, `custom_emojis`, `incoming_webhooks`, `outgoing_webhooks`, `sidebar_categories`, `reminder_custom_date`, `scheduled_draft_custom_date`. Enforced via `409 quota-exceeded` + `quota_changed` WS event, limit modals (channels, guests, storage), history banner, 10-day snoozable storage banner, and inline `<wc-ksuite-pro-upgrade-tag/>` gates.

---

## 16. Integrations, Webhooks, Bots, Interactive Dialogs & Plugins

- **Backstage (`/:team/integrations`):** CRUD for **Incoming Webhooks**, **Outgoing Webhooks** (trigger words, token regen), **Slash Commands**, **OAuth 2.0 Apps** (+ Outgoing OAuth Connections), **Bot Accounts** (create/enable/disable/tokens/roles), and **Custom Emojis**.
- **Interactive Dialogs (`open_dialog`):** Dynamic modals (`text`, `textarea`, `bool`, `radio`, `select` static or `users`/`channels` lookup), Markdown intro, validation, cancel notifications.
- **Mattermost Apps Framework:** Dynamic bindings, `AppsForm` modals, `OK`/`ERROR`/`FORM`/`NAVIGATE` responses.
- **Plugins & Marketplace:** Marketplace modal (All/Installed, search, install, statuses) and UI extension slots (`PostAction`, `FileUploadMethod`, `ChannelHeaderButton`, `Root`, `RightHandSidebarComponent`, `PostType`, `MainMenuAction`, `AppBar`).

---

## 17. Activity, Insights, Analytics & Security/Audit

- **Activity & Insights (`My Insights` / `Team Insights`, `1d` / `7d` / `28d`):** Top Channels (chart + join modal), Top Threads, Top Reactions, Top DMs / New Team Members, Least Active Channels (quick actions).
- **Admin Analytics:** Team statistics (seats, channels, posts/day, active/recent/new users) and System statistics (totals, DAU/MAU, sessions, files, charts, plugin stats).
- **Security & Audit:** Access History table (last 200 user audits with IP/session) and Active Sessions manager (OS/device icon, last activity, technical details, remote session revocation).

---

## 18. Keyboard Shortcuts

*(On macOS, `Ctrl` maps to `⌘` and `Alt` to `⌥`, unless noted.)*

| Category | Action | Shortcut (Win/Linux) |
| --- | --- | --- |
| **General** | Open/close keyboard shortcuts modal | `Ctrl+/` |
| **Navigation** | Previous / Next channel (incl. static LHS pages) | `Alt+Up` / `Alt+Down` |
| | Previous / Next unread channel | `Alt+Shift+Up` / `Alt+Shift+Down` |
| | Previous / Next / Direct team (`1–9`, `0`) | `Ctrl+Alt+Up/Down` / `Ctrl+Alt+[0-9]` |
| | Quick Switcher | `Ctrl+K` |
| | Open Direct Messages modal | `Ctrl+Shift+K` |
| | Open Settings (RHS) | `Ctrl+Shift+A` |
| | Recent Mentions (RHS) | `Ctrl+Shift+M` |
| | Focus message input | `Ctrl+Shift+L` |
| | Toggle RHS · Expand/shrink RHS | `Ctrl+.` · `Ctrl+Shift+.` |
| | Toggle Channel Info RHS | `Ctrl+Alt+I` (macOS `⌘+Shift+I`) |
| | Toggle unread-only channel filter | `Ctrl+Shift+U` |
| | Mark all messages as read | `Alt+Esc` |
| | Accessibility region navigation | `Ctrl+~` / `F6` (Desktop) / `Ctrl+F6` (Web) |
| **Messages** | Edit / Reply / React to latest post (empty input) | `Up` / `Shift+Up` / `Ctrl+Shift+\` |
| | Cycle sent message history | `Ctrl+Up` / `Ctrl+Down` |
| | Mark unread from post | `Alt+Click` on post |
| | Schedule post | `Shift+Alt+S` |
| **Formatting** | Bold · Italic · Link · Code · Strikethrough | `Ctrl+B` · `Ctrl+I` · `Ctrl+Alt+K` · `Ctrl+Alt+C` · `Shift+Alt+X` |
| | Ordered list · Unordered list · Blockquote | `Shift+Alt+7` · `Shift+Alt+8` · `Shift+Alt+9` |
| | Toggle formatting bar · Markdown preview · Emoji/GIF picker | `Ctrl+Alt+T` · `Ctrl+Alt+P` (`⌘+Shift+P`) · `Ctrl+Shift+E` / `Ctrl+Alt+E` |
| | Paste plain text · New line | `Ctrl+Shift+V` · `Shift+Enter` |
| **Search & Files** | Search in current channel · Upload files | `Ctrl+F` (`Ctrl+Shift+F` web) · `Ctrl+U` |
| **Calls** | Join · Mute · Raise hand · Share screen · Participants · Leave · Push-to-talk | `Ctrl+Alt+S` · `Ctrl+Shift+Space` · `Ctrl+Shift+Y` · `Ctrl+Shift+E` · `Alt+P` · `Ctrl+Shift+L` · Hold `Space` |
| **Browser / App** | History Back / Forward · Zoom | `Alt+Left/Right` (`⌘+[/]`) · `Ctrl++/-` |

---

## 19. Desktop App Features (`desktop-kChat`)

- **Multi-Server & Views:** Vertical servers sidebar (avatars, unread/mention badges, drag-and-drop reorder, `1–9` shortcuts), add/edit/remove server modals with URL validation/ping, isolated `WebContentsView` per server/tab (history, `Ctrl+F` find, zoom, loading screen, plugin popups, welcome carousel).
- **Native kMeet Call & Dialing Windows:**
  - **`CallDialingWindow`:** Frameless `alwaysOnTop` 280×230 popup with **OS DND awareness** (defers popup until main window focus for up to 30s then auto-declines, or shows silently if focused).
  - **`KmeetCallWindow`:** Dedicated `JitsiMeetExternalAPI` window using `@infomaniak/jitsi-meet-electron-sdk` with **Screen Sharing** (PipeWire Wayland, macOS ScreenCapture permission check), **Always-on-Top PiP**, **Remote Draw / Annotation**, **Power Monitor**, and external link routing.
- **OS Notifications, DND, Tray & Badges:**
  - Native notifications (click focuses and navigates to exact channel/team, Windows per-channel deduplication, custom sounds, taskbar flash, macOS Dock bounce, download/update notifications).
  - **Cross-Platform OS DND Detection:** `macos-notification-state` (macOS), `windows-focus-assist` (Windows), GNOME `gsettings` (Linux).
  - **System Tray & Badges:** Themed tray icon (`use_system`/`light`/`dark`), quick-switch up to 9 servers, minimize-to-tray / start-minimized; badges (`1–99`, `99+`, `•`, `!`) via Windows canvas overlay, macOS Dock, and Linux Unity.
- **Downloads Manager:** Persisted history (`downloads.json`), configurable location (Linux XDG / macOS security-scoped bookmarks), header dropdown with progress, open file/folder, cancel, clear, and app-update download progress.
- **Security, Deep Links & Networking:** `kchat://` protocol handler (single-instance), external protocol confirmation dialog, OAuth token encryption via Electron `safeStorage`, self-signed certificate & trusted origin manager, OS permissions manager (camera/mic/screen/notifications), proxy support.
- **Updates, Spellchecker, Menus & Diagnostics:** Hourly auto-updater (`electron-updater`, 24h reminder), multi-language native spellchecker + context menu, native menus + Developer Mode toggles, Desktop settings (auto-launch, GPU acceleration, log level, Windows GPO `RegistryConfig`), **12-step Diagnostics Suite** (connectivity, redacted config dump, performance metrics, crash reports, auth), `UserActivityMonitor` (idle/lock/unlock), and Sentry crash reporting.
