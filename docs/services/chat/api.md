# Infomaniak kChat API & Real-Time Protocol Specification

Standalone technical reference for `kerm-chat-api` and `kerm-chat-rt`.

Infomaniak kChat is a **Mattermost v10.5.0 frontend fork** running on a **custom Infomaniak PHP/Laravel backend**. Standard Mattermost clients do not work against it without handling the divergences documented below.

---

## 1. Authentication

All HTTP requests authenticate via a Bearer token:

```http
Authorization: Bearer <KERM_API_TOKEN>
```

- Validate tokens before transport: reject CR (`\r`), LF (`\n`), and NUL (`\0`) bytes, trim outer whitespace, and require non-empty visible ASCII.
- Never log, format in `Debug`, or embed tokens in error messages.

---

## 2. Two-Tier Host Routing

| Scope | Base Origin | Usage |
| --- | --- | --- |
| **Root discovery** | `https://kchat.infomaniak.com` | `GET /api/v4/users/me/servers` only |
| **Workspace API** | `https://<subdomain>.kchat.infomaniak.com` | All other `/api/v4/*` endpoints and `POST /broadcasting/auth` |
| **Real-time WS** | `wss://websocket.kchat.infomaniak.com` | Fixed canonical Pusher v7 WebSocket host (port 443) |

### Input Validation Rules (Pre-Transport)

- **`subdomain`**: Must match a valid DNS label `^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$`, and must not be a reserved prefix (`api`, `broadcasting`).
- **IDs (`team_id`, `channel_id`, `post_id`, `thread_id`, team-scoped `user_id`)**: 36-character UUIDs (not Mattermost's 26-character zbase32 IDs).
- **Infomaniak Account User ID (`me.user_id`)**: Positive integer (used in `presence-user.<ikUserId>`).

---

## 3. Divergences from Stock Mattermost & PHP/Laravel Quirks

1. **Raw JSON (no Infomaniak envelope):** Unlike `api.infomaniak.com` (`{ "result": "success", "data": ... }`), kChat returns top-level JSON directly.
2. **Empty associative arrays as `[]`:** PHP/Laravel serializes empty maps as `[]` instead of `{}` on several object fields (`posts`, `props`, `embed.data`, `metadata.images`, `notify_props`, `last_viewed_at_times`). Deserializers must coerce empty JSON arrays `[]` to empty maps while rejecting non-empty arrays.
3. **Integer booleans:** Presence/status `manual` and user `is_bot` fields may arrive as `boolean`, `0`, `1`, or `null` (reject other numbers, normalize to `bool`).
4. **History truncation flag (`has_limitation`):** Paginated post responses include `has_limitation` (may be a `bool` or a PHP timestamp string) indicating kSuite plan history caps. Normalize to `bool`.
5. **Channel unreads (`/unread` is `404`):** `GET /api/v4/users/me/channels/:id/unread` returns `404`. Derive unread & mention counts by combining:
   - `GET /api/v4/users/me/teams/:teamId/channels` (`total_msg_count`, `total_msg_count_root`)
   - `GET /api/v4/users/me/teams/:teamId/channels/members` (`msg_count`, `msg_count_root`, `mention_count_root`, `urgent_mention_count`, `last_viewed_at`)
   - Under Collapsed Reply Threads (`default_on` on kChat), channel unread state and badges reflect **root** activity only (`total_msg_count_root - msg_count_root > 0`, `mention_count_root > 0`, or `urgent_mention_count > 0`); unread thread replies belong in `GET /api/v4/users/me/teams/:teamId/threads?extended=true&unread=true` (and optionally `GET /api/v4/users/me/teams/unread` for team totals).
6. **Public avatars:** `public_picture_url` points to `https://avatar.storage.infomaniak.com/...` (no authenticated proxy needed).
7. **Built-in Infomaniak system emojis (11):** `:kchat:`, `:kmeet:`, `:calendar:`, `:chk:`, `:contacts:`, `:kdrive:`, `:ksuite:`, `:mail:`, `:kpaste:`, `:swisstransfer:`, `:tasks:` (served at `/static/emoji/:name.png`).
8. **Rate limiting & transient retries:** `ChatClient` applies bounded exponential backoff with jitter on idempotent reads for HTTP `429` (honoring `Retry-After` up to 30s), `408`, `5xx`, and transient transport errors, surfacing exhausted rate limits as typed `ApiError::RateLimited { retry_after_secs }`; non-idempotent mutations and `/broadcasting/auth` are never retried automatically, and real-time REST refreshes are coalesced in the client runtime.
9. **Webhook & bot posts (`props`):** Integration posts may carry the webhook creator's `user_id` alongside `props.from_webhook` / `props.from_bot` (`"true"` / `"1"` / `true` / `1`) and display overrides (`props.override_username`, falling back to `props.webhook_display_name` — only honored when `from_webhook`, `from_bot`, or `user.is_bot` is set, so regular human posts cannot spoof another author). Posts on `Post` and `ThreadRootPost` may also carry an empty `message` alongside Slack/Mattermost-style `props.attachments` entries (`pretext`, `color`, `author_name`, `author_link`, `title`, `title_link`, `text`, `fields`, `footer`, `image_url`, `thumb_url`, `fallback`). Named attachment `color` values may arrive prefixed with `#` by kChat's PHP handler (e.g. `"#good"`, `"#warning"`, `"#danger"`), `fields` may be `null`, `fields[].value` may be a non-string scalar (number/boolean/null), `fields[].short` may be a PHP `0`/`1`/bool/null, and malformed entries or non-array `props.attachments` values are logged at `debug` and skipped defensively.
10. **Internal permalink embeds (`metadata.embeds`):** When a post links to a same-workspace kChat permalink (`https://<subdomain>.kchat.infomaniak.com/.../pl/:postId`), kChat sets `props.previewed_post` and embeds the permission-checked target inside `metadata.embeds` with `type == "permalink"` and `data: { post_id, team_name, channel_id, channel_display_name, channel_type, post }` (where `post` is a full [`Post`], or omitted/`null` when the caller lacks permission). Even when a post contains multiple `/pl/:postId` URLs, kChat only populates **one** `permalink` embed (the last URL); clients resolve additional permalink targets via local cache or `GET /api/v4/posts/:postId`, and include missing quoted authors (`data.post.user_id`) in batch `POST /api/v4/users/ids` lookups.
11. **Server-synced drafts (`/api/v4/.../drafts`):** `GET /api/v4/users/me/teams/:teamId/drafts` returns both active drafts and scheduled messages (`scheduled_at != null`) with PHP `props: []` / `metadata: []`, `file_ids: null`, optional top-level `priority` (`PostPriority`, or PHP `[]`/`""`/`null`), and `root_id: ""` for channel drafts (or a root post UUID for thread drafts). Filter out entries with `delete_at > 0` or `scheduled_at != null`. `POST /api/v4/drafts` requires `user_id` (Laravel rejects payloads omitting it) alongside `channel_id`, `root_id` (`""` or UUID), `message`, `file_ids`, `props`, and optional `priority` (omitted for standard or thread drafts).
12. **Server slash commands (`/api/v4/.../commands*`):** `GET /api/v4/teams/:teamId/commands/autocomplete_suggestions` requires `team_id` in **both** the URL path and query string (live kChat returns HTTP `422` when the `team_id` query parameter is omitted) and returns `PascalCase` suggestion keys (`Complete`, `Suggestion`, `Hint`, `Description`, `IconData`, which may be missing or `null`). `POST /api/v4/commands/execute` returns HTTP `200` with an empty PHP array `[]` on silent success (e.g. `/online`); decoders treat `null`, `[]`, and `{}` as an empty `CommandResponse` while rejecting non-empty arrays.
13. **Voice messages (`custom_voice`):** Voice posts set `type == "custom_voice"` (`VOICE_POST_TYPE`) with an empty `message` and their primary audio attachment in `metadata.files[0]`. `FileInfo` carries optional `duration` (number or numeric string, in seconds) and `transcript` (`{ text, segments }` object, `null`, or PHP empty array `[]` while transcription is still pending; `post_edited` delivers the completed transcript).
14. **Partial batch sidebar category update responses:** Unlike `GET .../channels/categories` and single-category `PUT .../channels/categories/:categoryId`, batch `PUT /api/v4/users/me/teams/:teamId/channels/categories` returns partial `{ id, sorting, channel_ids }` objects (`BatchUpdatedCategory`, with `sorting` often `null`) omitting `type`, `display_name`, `collapsed`, `muted`, `user_id`, and `team_id`. Clients merge `channel_ids` (and non-null `sorting`) into existing local categories while preserving all omitted metadata.
15. **Direct `Group[]` array on channel groups:** Unlike stock Mattermost (`{ "groups": [Group, ...], "total_group_count": <n> }`), Infomaniak kChat's `GET /api/v4/channels/:channelId/groups` returns a bare top-level JSON array `[Group, ...]`. Clients decode both forms tolerantly via `ChannelGroupsResponse`.
16. **Message priority & acknowledgements (`metadata.priority` / `metadata.acknowledgements` / top-level `priority`):** PHP may serialize absent or empty priority / `metadata.acknowledgements` as `[]`, `""`, or `null` instead of an object/array, and `requested_ack` / `persistent_notifications` may arrive as booleans or `0`/`1`. Standard-priority and thread-scoped payloads omit priority on write: `POST /api/v4/posts` sends `metadata: { priority: { priority, requested_ack, persistent_notifications } }`, while `Draft` (`POST /api/v4/drafts`) and `ScheduledPost` (`POST/PUT /api/v4/posts/schedule`) carry a top-level optional `priority` object for `important` / `urgent` channel root messages.
17. **Forwarded email attachment posts (`mail_attachment`):** Posts forwarded from Infomaniak Mail set `type == "mail_attachment"` (`MAIL_ATTACHMENT_POST_TYPE`) and carry structured metadata in `props.mail_attachment` (`from`, `to`, `subject`, `created_at`). Unlike standard post timestamps in Unix milliseconds, `props.mail_attachment.created_at` arrives in Unix **seconds** (integer or numeric string), and absent/empty fields may serialize as `[]` or `null` on PHP.
18. **RHS info cards (`props.card`):** Posts (including bot/webhook and ephemeral posts) may carry raw Markdown in `props.card` for an inspectable RHS info card. Clients ignore non-string or whitespace-only values while preserving leading Markdown indentation.

---

## 4. HTTP Endpoints

All endpoints below target the **Workspace** host (`https://<subdomain>.kchat.infomaniak.com`) unless noted as **Root** (`https://kchat.infomaniak.com`).

### 4.1 Workspaces & Channels

| Operation | Method & Path | Notes |
| --- | --- | --- |
| List workspaces *(Root)* | `GET /api/v4/users/me/servers?user=true&status=true` | Returns workspace `id` (team UUID), `name` (subdomain), `display_name`, `user_id`, `role`, `status`, `badges`. |
| Current team user | `GET /api/v4/users/me` | Returns team-scoped `id` (UUID) and Infomaniak `user_id` (int). |
| Client config | `GET /api/v4/config/client?format=old` | Workspace client configuration (`ClientConfig`, including `MaxPostSize` parsed from string/integer with default `16383`). |
| Team unreads | `GET /api/v4/users/me/teams/unread` | Team-level unread message & mention totals. |
| Cloud plan limits | `GET /api/v4/cloud/limits` | Workspace cloud feature limits (`CloudLimits`, including optional `reminder_custom_date` accepting `bool`/`0`/`1`/`null` and optional `sidebar_categories` custom category quota). |
| Team channels | `GET /api/v4/users/me/teams/:teamId/channels` | Public (`O`), private (`P`), DM (`D`), group DM (`G`). |
| Channel stats | `GET /api/v4/channels/:channelId/stats` | Channel statistics (`ChannelStats`: `member_count`, `guest_count`, `pinnedpost_count`, `files_count`). |
| Channel memberships | `GET /api/v4/users/me/teams/:teamId/channels/members` | Used with `channels` to compute unread/mention counts. |
| List channel members | `GET /api/v4/channels/:channelId/members?page=<n>&per_page=<n>` | Paginated list of `ChannelMember` records (including `roles`, `scheme_user`, `scheme_admin`, `scheme_guest`). |
| Remove channel member | `DELETE /api/v4/channels/:channelId/members/:userId` | Removes `userId` from `channelId`; discards body on HTTP 2xx. |
| Update member scheme roles | `PUT /api/v4/channels/:channelId/members/:userId/schemeRoles` | `{ scheme_user, scheme_admin }` (promotes/demotes channel admins); discards body on HTTP 2xx. |
| List channel groups | `GET /api/v4/channels/:channelId/groups` | Lists user groups linked to `channelId` (`Vec<ChannelGroup>`; tolerates both bare `Group[]` and wrapped `{ groups, total_group_count }`). |
| List channel guests | `GET /api/v4/channels/:channelId/members/list_guest` | Lists external guest `User` records in `channelId`. |
| List pending channel guests | `GET /api/v4/channels/:channelId/members/pending_guest` | Lists pending guest email invitations (`Vec<PendingGuestInvite>`) for `channelId`. |
| Cancel pending guest invite | `DELETE /api/v4/teams/invites/email` | JSON body `{ id }` (non-empty invitation ID); discards body on HTTP 2xx. |
| Sidebar categories | `GET /api/v4/users/me/teams/:teamId/channels/categories` | Favorites, channels, DMs, custom categories (with `sorting`: `""` / `"manual"` / `"alpha"` / `"recent"`) & display `order`. |
| Create sidebar category | `POST /api/v4/users/me/teams/:teamId/channels/categories` | `{ user_id, team_id, display_name, type: "custom", channel_ids? }` → `ChannelCategory` (`403`/`409` when kSuite `sidebar_categories` quota is reached). |
| Update sidebar category | `PUT /api/v4/users/me/teams/:teamId/channels/categories/:categoryId` | `{ id, user_id, team_id, type, display_name, collapsed, muted, sorting, channel_ids }` → updated `ChannelCategory` (Laravel requires both `collapsed` and `muted`). |
| Batch-update categories | `PUT /api/v4/users/me/teams/:teamId/channels/categories` | `[UpdateChannelCategoryRequest, ...]` → partial `Vec<BatchUpdatedCategory>` (`{ id, sorting, channel_ids }`, omitting `type`/`display_name`/`collapsed`/`muted`/`user_id`/`team_id`; used for Favorite toggle & moving channels between categories). |
| Delete sidebar category | `DELETE /api/v4/users/me/teams/:teamId/channels/categories/:categoryId` | Deletes a custom category (server relocates channels back to standard categories). |
| Reorder categories | `PUT /api/v4/users/me/teams/:teamId/channels/categories/order` | `["<categoryId>", ...]` → confirmed `Vec<String>` display order. |
| Mark channel read | `POST /api/v4/channels/members/me/view` | `{ channel_id, prev_channel_id? }`. |
| Mark channels read *(batch)* | `POST /api/v4/channels/members/me/mark_read` | `{ channel_ids: ["<uuid>", ...] }` → `ViewChannelResponse` (`status`, `last_viewed_at_times`; used for Mark Category as Read). |
| Update channel notify props | `PUT /api/v4/channels/:channelId/members/:userId/notify_props` | `{ channel_id, user_id, mark_unread?: "all"\|"mention", desktop?: "default"\|"all"\|"mention"\|"none", desktop_threads?: "all"\|"none", push?: "default"\|"all"\|"mention"\|"none", push_threads?: "all"\|"none", ignore_channel_mentions?: "default"\|"on"\|"off", channel_auto_follow_threads?: "off"\|"on" }` (omitted fields are preserved; `email` is ignored by kChat). |
| Create channel | `POST /api/v4/channels` | `{ team_id, name, display_name, type: "O"\|"P", purpose?, header? }` → `Channel` (`403`/`409` on workspace quota or insufficient permissions). |
| List public team channels | `GET /api/v4/teams/:teamId/channels?page=<n>&per_page=<n>` | Paginated list of public channels in `teamId` → `Vec<Channel>`. |
| List archived team channels | `GET /api/v4/teams/:teamId/channels/deleted?page=<n>&per_page=<n>` | Paginated list of archived (soft-deleted) channels in `teamId` → `Vec<Channel>`. |
| Search channels | `POST /api/v4/channels/search` | `{ term, team_ids: [teamId], public?, private?, deleted?, page?, per_page? }` → `Vec<Channel>` (supports All/Public/Private/Archived directory filtering). Live kChat returns HTTP `422` on an empty `term`; `ChatClient::search_channels` short-circuits blank terms locally. |
| Join channel | `POST /api/v4/channels/:channelId/members` | `{ user_id }` → `ChannelMember` (adds the user to a public channel). |
| Patch channel metadata | `PUT /api/v4/channels/:channelId/patch` | `{ display_name?, header?, purpose? }` → updated `Channel`. |
| Archive channel | `DELETE /api/v4/channels/:channelId` | Soft-deletes (archives) `channelId` (`delete_at > 0`). |
| Restore archived channel | `POST /api/v4/channels/:channelId/restore` | Unarchives `channelId` (`delete_at == 0`) → restored `Channel`. |
| Convert channel privacy | `PUT /api/v4/channels/:channelId/privacy` | `{ privacy: "O"\|"P" }` → updated `Channel` (bidirectional Public ↔ Private; `403`/`409` on quota/permissions). |
| Convert GM to private channel | `POST /api/v4/channels/:channelId/convert_to_channel?team_id=:teamId` | `{ display_name, name }` → converted `Channel` (`type: "P"`, moves members & history into `teamId`; forbidden for guests; `403`/`409` on quota/permissions). |
| Create direct channel | `POST /api/v4/channels/direct` | `[userIdA, userIdB]` → `Channel` (`type: "D"`, idempotent if DM already exists). |
| Create group channel | `POST /api/v4/channels/group` | `[userIdA, userIdB, ...]` (3–8 total users including self; idempotent if GM already exists) → `Channel` (`type: "G"`). |
| Search group channels | `POST /api/v4/channels/group/search` | `{ term }` → `Vec<Channel>` (matching group messages by participant name/username). |

### 4.2 Posts, Threads, Reactions & Files

| Operation | Method & Path | Notes |
| --- | --- | --- |
| Channel posts | `GET /api/v4/channels/:channelId/posts` | Query: `before=<postId>` (older), `after=<postId>` (newer), or `around=<postId>` (surrounding window), plus `per_page=<n>`. Returns `{ order, posts, next_post_id, prev_post_id, has_limitation }` (`order` is newest-first; `next_post_id` points older, `prev_post_id` points newer). |
| Deleted posts *(since)* | `GET /api/v4/channels/:channelId/deleted_posts?since=:timestampMs` | Returns `Vec<Uuid>` of post IDs deleted in `channelId` since `since` (Unix ms); used during post-reconnect / lagged resync. |
| Get post | `GET /api/v4/posts/:postId` | Fetches a single `Post` by UUID (fallback when jumping to additional `/pl/:postId` URLs not embedded by kChat). |
| Send post | `POST /api/v4/posts` | `{ channel_id, message, root_id?, file_ids?, metadata?: { priority?: { priority, requested_ack, persistent_notifications } }, props? }` (`message` may be `""` when `file_ids` is non-empty; `metadata.priority` is only included for non-standard `important`/`urgent` root posts). |
| Edit post | `PUT /api/v4/posts/:postId/patch` | `{ message }` → updated `Post` (`PUT /api/v4/posts/:postId` returns HTTP 405 on kChat). |
| Post edit history | `GET /api/v4/posts/:postId/edit_history` | Returns `Vec<Post>` of historical revisions for `postId` (newest-first once normalized). |
| Restore post version | `POST /api/v4/posts/:postId/restore/:versionId` | Sends `Connection-Id` header (`""` when no Pusher socket ID is active); returns updated live `Post` (`403` when caller lacks edit permission). |
| Post info | `GET /api/v4/posts/:postId/info` | Fetches extended metadata for `postId` → `Post`. |
| Delete post | `DELETE /api/v4/posts/:postId` | Returns `{ status: "OK" }`. |
| Move thread | `POST /api/v4/posts/:postId/move` | `{ channel_id }` → moves the thread containing `postId` into `channel_id` (HTTP 2xx; `403` permission denied, `501` Wrangler disabled). Emits `system_wrangler` (`WRANGLER_POST_TYPE`) system posts with `props.TranslationID` (5 known move-thread variants), optional `props.NumMessages` (integer or PHP numeric string), and optional `props.MovedThreadPermalink`. |
| Mark post unread | `POST /api/v4/users/:userId/posts/:postId/set_unread` | Marks the channel containing `postId` unread starting from `postId`; discards raw response body after verifying HTTP 2xx. |
| Post thread | `GET /api/v4/posts/:postId/thread` | Query: `perPage=<n>`, optional `fromPost=<postId>`, `direction=up\|down`. |
| Followed threads | `GET /api/v4/users/me/teams/:teamId/threads?extended=true[&unread=true][&per_page=N][&before=:threadId]` | Lists all or unread followed threads (`total_unread_threads`, `total_unread_mentions`, cursor pagination via `before`). |
| Mark thread read | `PUT /api/v4/users/me/teams/:teamId/threads/:threadId/read/:timestampMs` | Discards raw response body after verifying HTTP 2xx (tolerates PHP `post.metadata` `""` quirks and empty `204` bodies). |
| Mark all threads read | `PUT /api/v4/users/me/teams/:teamId/threads/read` | Marks all followed threads in `teamId` as read; discards raw response body after verifying HTTP 2xx. |
| Mark thread unread | `POST /api/v4/users/me/teams/:teamId/threads/:threadId/set_unread/:postId` | Marks a thread unread starting from `postId`; discards raw response body after verifying HTTP 2xx. |
| Follow / unfollow thread | `PUT` / `DELETE /api/v4/users/me/teams/:teamId/threads/:threadId/following` | Follows (`PUT`) or unfollows (`DELETE`) a thread. |
| Add reaction | `POST /api/v4/reactions` | `{ user_id, post_id, emoji_name }`. |
| Remove reaction | `DELETE /api/v4/users/me/posts/:postId/reactions/:emojiName` | URL-encode `emojiName`. |
| Flagged posts | `GET /api/v4/users/me/posts/flagged?team_id=:teamId&page=<n>&per_page=<n>` | Saved/flagged messages → `PostList` (handles PHP `posts: []`). |
| Flag / unflag post | `PUT /api/v4/users/me/preferences` / `POST /api/v4/users/me/preferences/delete` | `[{ user_id, category: "flagged_post", name: "<postId>", value: "true" }]` → `{ status: "OK" }`. |
| Pin / unpin post | `POST /api/v4/posts/:postId/pin` / `POST /api/v4/posts/:postId/unpin` | Pins or unpins `postId` in its channel; returns `{ status: "OK" }`. |
| Acknowledge / unacknowledge post | `POST /api/v4/users/:userId/posts/:postId/ack` / `DELETE /api/v4/users/:userId/posts/:postId/ack` | Records (`POST` → `PostAcknowledgement`) or removes (`DELETE` → HTTP 2xx) a recipient's acknowledgement on a post with `requested_ack: true` (server enforces a 5-minute undo window). |
| Channel pinned posts | `GET /api/v4/channels/:channelId/pinned` | Lists pinned posts in `channelId` → `PostList` (handles PHP `posts: []`). |
| Upload file | `POST /api/v4/files` | `multipart/form-data` (`channel_id`, `files`) → `{ file_infos: [FileInfo], client_ids }` (100 MB workspace max; image `FileInfo` records include optional `width` and `height` in pixels). |
| Download file | `GET /api/v4/files/:fileId` | Returns raw binary file bytes (`HTTP 200`, no redirect) with `Authorization: Bearer`. |
| External image proxy | `GET /api/v4/image?url=:encodedUrl` | Proxies an external `http(s)://` image with `Authorization: Bearer` when `ClientConfig.HasImageProxy == "true"` (falls back to direct unauthenticated fetch on proxy failure or when disabled). Post responses expose optional dimensions/format via `PostMetadata.images` (`HashMap<String, PostImage>`, coercing PHP `[]` to `{}`). |

### 4.3 Drafts, Scheduled Posts & Reminders

| Operation | Method & Path | Notes |
| --- | --- | --- |
| Team drafts | `GET /api/v4/users/me/teams/:teamId/drafts` | Lists channel and thread drafts (and scheduled messages); filter `delete_at == 0` and `scheduled_at == null`. |
| Upsert draft | `POST /api/v4/drafts` | `{ user_id, channel_id, root_id, message, file_ids, props, priority? }` (`user_id` required by kChat; `root_id` is `""` for channel drafts; `priority` omitted for standard/thread drafts) → `201 Created` `Draft`. |
| Delete draft | `DELETE /api/v4/users/me/channels/:channelId/drafts[?root_id=:rootPostId]` | Returns `{ status: "OK" }`. |
| Scheduled posts | `GET /api/v4/posts/scheduled/team/:teamId?includeDirectChannels=true` | Returns `{ "<team_id>": [ScheduledPost, ...], "directChannels": [ScheduledPost, ...] }` (buckets may be omitted or `null`, empty responses may be `[]` on PHP); flatten & deduplicate by `id`. |
| Create scheduled post | `POST /api/v4/posts/schedule` | `{ user_id, channel_id, root_id, message, file_ids, props, scheduled_at, priority? }` (`scheduled_at` in Unix ms, `root_id` `""` or UUID, `priority` omitted for standard/thread posts) → `ScheduledPost` (`403` on plans without scheduled messages). |
| Update scheduled post | `PUT /api/v4/posts/schedule/:id` | `{ id, user_id, channel_id, root_id, message, file_ids, props, scheduled_at, priority? }` → updated `ScheduledPost`. |
| Delete scheduled post | `DELETE /api/v4/posts/schedule/:id` | Discards raw response body after verifying HTTP 2xx (tolerates `ScheduledPost`, `{"status":"OK"}`, or empty `200`/`204`). |
| Active reminders | `GET /api/v4/users/me/reminders` | Lists active post reminders (`Vec<PostReminder>`: `id`, `post_id`, `team_user_id`, `planned_at` RFC 3339 string). |
| Set post reminder | `POST /api/v4/users/me/posts/:postId/reminder` | `{ target_time }` preset (`"30 minutes"`, `"1 hour"`, `"2 hours"`, `"tomorrow"`, `"monday"`) or Unix seconds integer; discards body after HTTP 2xx (`201 {"status":"pending"}`; `403` plan-restricted custom date, `422` invalid time). |
| Delete reminder | `DELETE /api/v4/users/me/reminders/:reminderId` | Discards raw response body after verifying HTTP 2xx (`200 {"status":"OK"}`; tolerates `204`). |

### 4.4 Search, Users, Status & Emojis

| Operation | Method & Path | Notes |
| --- | --- | --- |
| Search posts | `POST /api/v4/teams/:teamId/posts/search` | JSON body `{ terms, is_or_search, page, per_page, time_zone_offset? }` (`is_or_search: false` for Messages search, `true` for Recent Mentions) → `PostSearchResults` (`order`, `posts`, `matches`, `next_post_id`, `has_next`, `has_limitation`; handles PHP `posts: []` / `matches: []`). |
| Search files | `POST /api/v4/teams/:teamId/files/search` | JSON body `{ terms, is_or_search, page, per_page, time_zone_offset? }` → `FileSearchResults` (`order`, `file_infos`, `next_file_info_id`, `has_limitation`; handles PHP `file_infos: []`). |
| Batch users | `POST /api/v4/users/ids` | JSON body: `string[]` (team-scoped user UUIDs). |
| List team users | `GET /api/v4/users?in_team=:teamId&page=<n>&per_page=<n>` | Lists workspace members → `Vec<User>`. |
| Search users | `POST /api/v4/users/search` | JSON body `{ term, team_id, allow_inactive: false }` → `Vec<User>`. Live kChat returns HTTP `422` on an empty `term`; `ChatClient::search_users` short-circuits blank terms locally. |
| Batch statuses | `POST /api/v4/users/status/ids` | JSON body: `string[]` (user UUIDs). Returns `online`/`away`/`dnd`/`offline`. |
| Own status | `GET /api/v4/users/me/status` | Returns `{ user_id, status, manual, last_activity_at, dnd_end_time }`. |
| Update own status | `PUT /api/v4/users/me/status` | `{ user_id, status: "online"\|"away"\|"dnd"\|"offline" }` → `UserStatus`. |
| Set custom status | `PUT /api/v4/users/me/status/custom` | `{ emoji, text, duration?, expires_at? }` → `{ status: "OK" }`. |
| Clear custom status | `DELETE /api/v4/users/me/status/custom` | Returns `{ status: "OK" }`. |
| User preferences | `GET /api/v4/users/me/preferences` / `PUT /api/v4/users/me/preferences` | Lists or upserts `UserPreference[]` (e.g. `sidebar_settings / show_unread_section`, `display_settings / collapse_previews`, `flagged_post`, `direct_channel_show` with `name = <peerUserId>`, `group_channel_show` with `name = <channelId>`, value `"true"`/`"false"`). |
| Custom emojis | `GET /api/v4/emoji?page=<n>&per_page=200` | Workspace custom emoji definitions. |
| Custom emoji image | `GET /api/v4/emoji/:emojiId/image` | Raw image bytes for a workspace custom emoji (`Authorization: Bearer`). |

### 4.5 Conferences & Slash Commands

| Operation | Method & Path | Notes |
| --- | --- | --- |
| Active conferences | `GET /api/v4/conferences` | Lists active kMeet conferences visible to the user (`id`, `channel_id`, `url`, `user_id`, `create_at`, tolerant `participants` array/map/null). |
| Start conference | `POST /api/v4/conferences` | `{ channel_id }` → `ConferenceJoin` (`id`, `channel_id`, `url`, redacted `BearerToken` `jwt`, optional `name`). |
| Answer conference | `POST /api/v4/conferences/:callId/answer` | Joins an active call → `ConferenceJoin` (`jwt` redacted in `Debug`). |
| Cancel / decline conference | `POST /api/v4/conferences/:callId/{cancel,decline}` | Cancels or declines an active call (empty/ignored JSON body). |
| Command suggestions | `GET /api/v4/teams/:teamId/commands/autocomplete_suggestions?team_id=:teamId&channel_id=:channelId&user_input=:input` | Lists server slash-command autocomplete suggestions (`PascalCase` keys `Complete`, `Suggestion`, `Hint`, `Description`, `IconData`); `team_id` must be sent in both path and query string (`422` otherwise). |
| Execute command | `POST /api/v4/commands/execute` | `{ channel_id, team_id, command, root_id? }` (`command` must start with `'/'`) → `CommandResponse` (`response_type`, `text`, `username`, `attachments`, `props`, `goto_location`, `trigger_id`; tolerates PHP `200 []` on silent success). |

---

## 5. Real-Time Protocol (Pusher v7)

kChat does **not** use `/api/v4/websocket`. It uses **Pusher Channels Protocol v7**:

### 5.1 Connection & Handshake

1. Open TLS WebSocket to:
   ```text
   wss://websocket.kchat.infomaniak.com/app/kchat-key?protocol=7&client=kerm-chat&version=<version>&flash=false
   ```
2. Server sends `pusher:connection_established` whose JSON `data` string contains `{ "socket_id": "<id>", "activity_timeout": <secs> }`.
3. Echo suppression (`X-Socket-Id`):
   - After initial channel subscriptions succeed, `run_session` sets `established.socket_id` on the shared `ChatClient`, which attaches `X-Socket-Id: <socket_id>` to outgoing HTTP requests so the kChat backend suppresses duplicate Pusher echo broadcasts back to the originating WebSocket.
   - On disconnect or session teardown, the guard compare-and-clears via `clear_socket_id_if` so an exiting session never clears a newer session's `socket_id` during a workspace switch.
4. Keepalive & lifecycle:
   - If no message arrives within `activity_timeout`, send `{ "event": "pusher:ping", "data": {} }` and expect `pusher:pong` within `pong_timeout`; reconnect with bounded exponential backoff and equal jitter (`[ceiling / 2, ceiling]`) if unresponsive.
   - `RealtimeCommand::Wake` immediately interrupts any active reconnect backoff sleep (resetting the attempt counter) or, when already connected, immediately sends `pusher:ping` and arms `pong_timeout` (unless a ping is already in flight) to detect dead half-open TCP sockets after OS sleep/resume.
   - Graceful shutdown: dropping the event receiver signals `run_session` to send a WebSocket Close frame (`ws.close(None)`) before exiting.

### 5.2 Channel Authorization & Subscription

For each active workspace:
- `private-team.<teamId>`
- `presence-teamUser.<teamUserId>` *(team-scoped `me.id` UUID)*
- `presence-user.<ikUserId>` *(numeric Infomaniak `me.user_id`)*
- `presence-channel.<channelId>` *(dynamically subscribed for the currently open channel to receive/send `client-user_typing` and receive `client-user_recording` events wrapped in `{ action: "client-user_typing" | "client-user_recording", seq, data: { channel_id, parent_id, user_id } }`, where `seq` is monotonic per session and `parent_id` is `""` for top-level channel activity or the root post UUID for thread-scoped activity)*

To subscribe to a private/presence channel:
1. Call `POST https://<subdomain>.kchat.infomaniak.com/broadcasting/auth` with `Authorization: Bearer <token>` and `Content-Type: application/x-www-form-urlencoded`:
   ```text
   socket_id=<socketId>&channel_name=<channelName>
   ```
2. Response JSON contains `{ "auth": "...", "channel_data"?: "...", "shared_secret"?: "..." }`.
3. Send over WebSocket:
   ```json
   {
     "event": "pusher:subscribe",
     "data": {
       "channel": "<channelName>",
       "auth": "<auth>",
       "channel_data": "<channel_data if present>"
     }
   }
   ```
4. Server replies with `pusher_internal:subscription_succeeded`, or `pusher:subscription_error` on failure.
   - On `pusher:subscription_error`, the session logs a warning, emits `RealtimeEvent::Warning`, and schedules a bounded delayed resubscribe (default `2s` delay, max `3` retries per channel per connection) when the errored channel belongs to an active workspace or watched channel subscription.
   - On dynamic `WatchChannel` authorization failures, permanent errors (`401`/`403`/other `4xx`) emit a non-blocking `Warning` without retrying, whereas transient failures (`5xx`, `408`, `429`, transport errors) emit a `Warning` and schedule a bounded delayed retry via the same per-connection retry timer.

### 5.3 Upstream Event Taxonomy

Note: Laravel/Pusher event names may carry a leading dot (e.g. `.posted` or `posted`); normalize by stripping a leading `.` and lowercasing. Ignore `pusher:*` and `pusher_internal:*` for domain dispatch.

- **Post events:** `posted`, `post_edited`, `post_deleted`, `post_unread`, `post_acknowledgement_added`, `post_acknowledgement_removed`, `persistent_notification_triggered`, `ephemeral_message` (unpersisted per-user bot/command post with `data.post` as JSON object or double-encoded JSON string, missing/blank `id`/`user_id`/`create_at`/`message` normalized client-side and `type` forced to `system_ephemeral`; must not trigger REST channel/post refreshes or unread notifications), `reaction_added`, `reaction_removed`, `thread_updated`, `thread_read_changed`, `thread_follow_changed`, `scheduled_post_created`, `scheduled_post_updated`, `scheduled_post_deleted`
- **Channel / membership events:** `channel_created`, `channel_deleted`, `channel_restored`, `channel_updated`, `channel_converted`, `channel_viewed`, `multiple_channels_viewed`, `channel_member_updated`, `channel_scheme_updated`, `channel_group_added`, `channel_group_removed`, `direct_added`, `group_added`, `new_user`, `user_added`, `user_removed`, `added_to_team`, `leave_team`, `update_team`, `delete_team`, `sidebar_category_created`, `sidebar_category_updated`, `sidebar_category_deleted`, `sidebar_category_order_updated`, `emoji_added` (refreshes workspace custom emojis via `GET /api/v4/emoji` without triggering a channel catalog refresh), `preference_changed`, `preferences_changed`, `preferences_deleted` (apply `sidebar_settings / show_unread_section` live and refresh both the channel catalog and flagged/saved posts)
- **Presence / status events:** `status_change` (refreshes user presence via `POST /api/v4/users/status/ids`), `user_updated`, `custom_status_changed` (refresh the affected user profile via `GET /api/v4/users/me` when targeting the authenticated user or lacking a `user_id`, or `POST /api/v4/users/ids` for other users; payloads may carry top-level `data.user_id` or object/double-encoded `data.user.id`)
