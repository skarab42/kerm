# Headless Chat Core (`kerm-chat-core`) — Architecture & Module Ownership

> **Related ADRs:** [ADR 0002: Workspace Boundaries & Headless Chat Core](../../adr/0002-headless-chat-core.md), [ADR 0004: Four-Layer Workspace & Mechanical Boundary Enforcement](../../adr/0004-four-layer-workspace-and-mechanical-boundaries.md)

---

## 1. Goals & Non-Goals

### Goals

1. Extract **UI-agnostic shared app utilities** (`crates/core/kerm-app`) from `crates/ui/kerm-tui` so domain crates never transitively depend on `clap`, `ratatui`, or `crossterm`.
2. Extract a **100% UI-agnostic, locale-agnostic chat domain crate** (`crates/services/kerm-chat-core`) from `crates/apps/kerm-chat` owning domain models, loaders (including DM user/channel and `/meet` conference/launch helpers), attachments + clipboard capture, slash + inline command completion, chat Markdown preprocessing, notification policy/mentions/cooldown/badge math, Pusher v7 payload decoding + `RealtimeSyncState`, reactions, typing tracking, sidebar partitioning + `/mute` resolution, message buffering/author/attachment helpers, thread sessions + threads inbox, draft store + clear policy, fuzzy workspace/channel/DM/user/saved-post lookup + custom status parsing, local permalink upgrade + jump resolution, concurrency sync primitives (`RefreshCoalescer`, `SerializedWriteQueue`, `WriteBarrier`), config, and UI-agnostic onboarding storage/feedback types.
3. Preserve **100% behavioral parity** in `kerm-chat` with zero regressions.
4. Keep every workspace layer small, independently testable without a terminal, and green on all verification gates (`fmt`, `clippy`, `doc`, `xtask`, `test`, `deny`, `dry4rust`, `jscpd`).

### Non-Goals

- Changing any kChat REST/Pusher wire protocol behavior or user-facing `kerm-chat` UX.
- Refactoring `kerm-meet` (it continues depending on `kerm-tui`, which re-exports `kerm-app` primitives seamlessly).
- Introducing speculative or unused state/reducer scaffolding inside `kerm-chat-core` (YAGNI).

---

## 2. Chat Crate Dependency Summary

For the full 4-layer workspace tree and dependency direction, see [`docs/architecture.md` §1](../../architecture.md#1-4-layer-workspace-layout). Within the chat stack:

- **`kerm-app` (`crates/core/kerm-app`):** UI-agnostic utilities (`brand`, `clipboard`, `completion`, `custom_file`, `emoji`, `fuzzy`, `history`, `i18n`, `logging`, `markdown_scan`, `media`, `notify`, `os`, `prefs`, `presets`, `text`, `theme`, `update`, `url`).
- **`kerm-chat-core` (`crates/services/kerm-chat-core`):** Depends on `kerm-core`, `kerm-app`, `kerm-chat-api`, and `kerm-chat-rt`; owns `attachments`, `command`, `config`, `domain`, `drafts`, `loader`, `lookup`, `markdown`, `messages`, `model`, `notify`, `onboarding`, `permalink`, `reactions`, `realtime`, `reminders`, `scheduled`, `sidebar`, `sync`, `thread`, `threads_view`, `typing`, and `validation`.
- **`kerm-chat` (`crates/apps/kerm-chat`):** Thin TUI shell assembling `kerm-chat-core` and `kerm-tui` (Ratatui views, `TextArea`, `Keymap`, mouse hit-testing, TEA loop, `locales/{en,fr}.toml`).

### Strict Dependency Invariants

Mechanically enforced by `xtask/` (`cargo xtask check` / `cargo xtask boundaries` and `cargo nextest run --workspace`):

- `crates/core/*` (`kerm-core`, `kerm-app`) and `crates/services/*` (`kerm-chat-core`, etc.) MUST NOT depend on `clap`, `ratatui`, `ratatui-textarea`, `crossterm`, `keybinds`, `tui-markdown`, `rust-i18n`, or any `crates/ui/*` crate.
- `crates/ui/*` (`kerm-tui`) MUST NOT depend on `crates/services/*` or `rust-i18n`.
- `kerm-core` MUST NOT depend on any internal workspace crate or UI/app utility crates (`arboard`, `emojis`, `jiff`, `notify-rust`, `nucleo-matcher`).

---

## 3. Detailed Module Ownership Map

### 3.1 `kerm-tui` → `kerm-app` Extraction

| Module / Symbols | Destination | Notes |
| --- | --- | --- |
| `fuzzy` (`FuzzyMatcher`, `FuzzyQuery`, `FuzzyQuery::new_normalized`) | `kerm-app::fuzzy` | Pure `nucleo-matcher` wrapper with optional diacritic-insensitive matching. |
| `emoji` (`replace_shortcodes`, `replace_shortcodes_multiline`, `resolve_shortcode_glyph`, `format_inline_text`, `format_multiline_text`) | `kerm-app::emoji` | Unicode-safe display sanitization + `emojis` lookup; `kerm-tui::emoji` wraps with terminal cell-width sanitization (`sanitize_terminal_text` / `sanitize_multiline_text`). |
| `completion` (`CommandDef`, `CompletionVisibility`, `SlashInput`, `SlashCompletion { hint, description, … }`, `InlineToken`, `InlineTriggerKind` including `Channel`, `InlineCycleState`, `detect_inline_token`, `parse_slash_input`, `dispatch_slash_completion`, `complete_named_subcommands`, `complete_theme_names`, …) | `kerm-app::completion` | Pure string/token logic. `replace_inline_token`, `active_inline_token`, `apply_inline_tab_completion`, `complete_theme_arg`, and `complete_keymap_arg` remain in `kerm-tui::completion`. |
| `history` (`InputHistory`) | `kerm-app::history` | Pure ring/cursor history. |
| `i18n` (`FALLBACK_LOCALE`, `SUPPORTED_LOCALES`, `detect_locale`, `normalize_locale`, `extract_toml_keys`) | `kerm-app::i18n` | Locale detection & TOML parity helper. |
| `logging` (`tracing-appender` file logger) | `kerm-app::logging` | Shared file logging across `kerm` apps. |
| `markdown_scan` (Markdown link, fence, structural scanning & `find_chat_tokens` / `ChatTokenKind` / `ChatTokenMatch`) | `kerm-app::markdown_scan` | Pure UI-agnostic Markdown and inline chat token (`@mention`, `#hashtag`, `~channel`) scanning utilities. |
| `prefs` (`UiPreferences`, `UiConfigStore`) | `kerm-app::prefs` | Shared `config.toml` `[ui]` persistence (`theme`, `lang`, `update_check`, zero `clap`). `CommonCliArgs` and `save_if_overridden` live in `kerm-tui::cli`. |
| `text` (`format_date`, `format_hhmm`, `init_local_offset`, `sanitize_display_text`, `sanitize_display_multiline_text`, `sanitize_pasted_text`, `sanitize_text_with`, `replace_home_prefix`, `shorten_path_display`, `strip_http_scheme`, `with_timezone_override`) | `kerm-app::text` | Unicode-safe display/paste sanitization and char-based path/URL helpers. `sanitize_terminal_text`, `sanitize_multiline_text`, `truncate_to_width`, `truncate_middle`, and width-based `shorten_path_display`/`shorten_url_display` live in `kerm-tui::text`. |
| `theme` (`Rgb`, `NamedColor`, `ThemeColor`, `ThemePalette`, `PaletteEntry`, `PaletteRegistry`, `parse_color`, `format_color_toml`, `create_theme_file`, `create_and_open_theme_file`, …) | `kerm-app::theme` | UI-agnostic color palettes (`is_light`, `surface_bg`, `surface_fg`), `.toml` parser, registry, and file scaffolding. `kerm-tui::theme` is a thin Ratatui adapter (`Theme`, `ThemeRegistry` including `ThemeRegistry::validate_cli_theme`, `theme_file_outcome_banner_parts`). |
| `custom_file` (`NamedEntry`, `normalize_custom_name`, `parse_custom_command_arg`, `collect_sorted_toml_paths`, `read_custom_toml_entry`, …) | `kerm-app::custom_file` | Shared `.toml` naming, scanning, and subcommand parsing; `validate_cli_named` stays in `pub(crate)` `kerm-tui::custom_file`. |
| `clipboard::write_os_clipboard` | `kerm-app::clipboard` | `arboard` OS clipboard; OSC 52 (`write_osc52_clipboard`) stays in `kerm-tui::clipboard`. |
| `notify` (`send_native_os_notification`, `sanitize_notification_field`, `sanitize_notification_payload`, `filter_notification_chars`) | `kerm-app::notify` | `notify-rust` OS notification & payload sanitization; `send_desktop_notification`, OSC 99/777/9/0 & `BEL` stay in `kerm-tui::notify`. |
| `os` (`open_file_in_os`, `open_target_in_os`) | `kerm-app::os` | OS launcher (`open`/`xdg-open`/PowerShell `Start-Process` with `CREATE_NO_WINDOW` on Windows). |
| `media` (`RgbaFrame { width, height, rgba }`) | `kerm-app::media` | Shared decoded RGBA8 image/video frame primitive (re-exported by `kerm-tui::graphics`). |
| `brand` (`BrandIcon` 7×7 pixel matrices & serial codes) | `kerm-app::brand` | Pure pixel data; Ratatui rendering stays in `kerm-tui::components::brand`. |
| `update` (`UpdatePhase`, `format_update_badge`, `apply_update_event`, `apply_update_check_outcome`, `apply_update_install_outcome`) | `kerm-app::update` | UI-agnostic update state machine (no scroll); `kerm-tui::components::update_modal` wraps it with TUI scroll/rendering. |
| `presets` (`ThemePreset`, `join_preset_names`, `parse_preset_name`, `wrap_index`) | `kerm-app::presets` | `KeymapPreset` (with `clap::ValueEnum`) lives in `kerm-tui::keymap::preset`. |
| `cli`, `config` (`[tui]`), `terminal`, `graphics`, `keymap` (`keybinds`/`crossterm`), `components/*`, `text_wrap`, Ratatui `theme` adapter | **Stays in `kerm-tui`** | Terminal & CLI primitives. |

> **Compatibility:** `kerm-tui` re-exports moved symbols from `kerm-app` so `kerm-meet` compiles with zero churn.

---

### 3.2 `kerm-chat` → `kerm-chat-core` vs `kerm-chat` (TUI)

| Layer | `kerm-chat-core` | `kerm-chat` (TUI) |
| --- | --- | --- |
| **Config** | `kerm-chat-core::config` (`UserConfig`, `ConfigStore`, `NotificationConfig`, `NotifyMode`) | CLI flag wiring (`cli.rs`), `app.rs`, `/notify` modal radio index (`notify_mode_index`) |
| **Loaders** | `kerm-chat-core::loader` (all 15 submodules: `channels` including `load_channel_stats`, `dm` (`list_team_users`, `search_users`, `create_direct_channel`), `drafts`, `errors`, `external_image` (`ExternalImageClient`, `ExternalImageError`, `MAX_EXTERNAL_IMAGE_BYTES`), `files` (`AttachmentPostRequest`, `upload_pending_attachments`), `meet` (`MeetLaunchRequest`, `MeetSpawnError`, `start_or_answer_conference`, `cancel_or_decline_conference`, `clean_https_browser_url`, `find_kerm_meet_binary`, `build_kerm_meet_args`, `spawn_kerm_meet_blocking`), `posts` (including `get_post`, `load_deleted_posts`, `mark_post_unread`, `pin_post`, `unpin_post`, `load_pinned_posts`), `reminders` (`LoadedReminders`, `load_reminders`, `set_post_reminder`, `delete_reminder`), `scheduled` (`load_scheduled_posts`, `apply_scheduled_post_mutation`, `send_scheduled_post_now`, `ScheduledPostMutation`, `ScheduledPostOutcome`, `SendScheduledNowOutcome`), `search`, `status`, `threads`, `workspace` (`load_workspace`, `load_servers`, `load_conferences`, `refresh_custom_emojis`, including best-effort bootstrap loading of server slash commands into `WorkspaceSnapshot::server_commands`, client config `MaxPostSize` into `WorkspaceSnapshot::max_post_size`, cloud plan limits into `WorkspaceSnapshot::reminder_custom_date`, and active kMeet calls into `WorkspaceSnapshot::active_conferences`), `workspace_target`, plus typed `LoadError` / `LoadErrorKind` / `LoadErrorReason`) | Localized error formatting (`i18n.rs`), TUI suspend/resume handoff (`runtime/meet_launch.rs`) |
| **Domain Models & Onboarding** | `kerm-chat-core::domain` (`ChannelEntry`, `SidebarSectionTitle`, `SidebarHeader`, `SidebarRow` with `ThreadsView`/`DraftsView` and without visual spacers, `SidebarMuteTarget`, `DraftKey`, `DraftEntry`, `TypingIndicator`, `MainView`, `ThreadsFilter`, `DraftsTab`, `LoadStatus`, `LoadedPostPage` without scroll flags, `EditingPost`, `PaginationState`, `MutedVisibility`), `kerm-chat-core::model` (`WorkspaceSnapshot` including `max_post_size`, `dm_peer_id`), `kerm-chat-core::onboarding` (`OnboardingSaveMode`, `OnboardingStorage`, `OnboardingFeedback`) | TUI-only view/screen/focus types (`Screen`, `OnboardingFocus`, `OnboardingState`, `cycle_onboarding_save_mode`, sidebar visual spacers, `LayoutRegions`, `MessageRenderCache`, `MouseCapture`, `TextArea` buffers, modals) |
| **Notifications & Realtime** | `kerm-chat-core::notify` (`CHANNEL_NOTIFY_COOLDOWN`, `ThreadFollowState`, `IncomingPostNotifyContext`, `resolve_thread_follow_state`, `total_unread_badge_count`, `post_mentions_user`, `should_notify_incoming_post`), `kerm-chat-core::realtime` (`RealtimeSyncState` with sync/disconnect watermarks and `DELETED_POSTS_SKEW_MS`, `is_workspace_subscription_channel`, `is_thread_meta_event`, `is_scheduled_post_event`, `extract_event_post`, `extract_ephemeral_post`, `extract_deleted_post_target`, `extract_event_channel_id`) | Localized notification title/body & `SessionEffect::Notify`/`SetWindowTitle` (`action/notify.rs`), TEA effect emission & TUI status banners (`action/realtime.rs`) |
| **Concurrency & Sync** | `kerm-chat-core::sync` (`RefreshCoalescer<T>`, `SerializedWriteQueue<K>`, `WriteBarrier<M>`) | `RuntimeContext` task wiring (`runtime/context.rs`, `runtime/draft_tasks.rs`, `runtime/search_tasks.rs`) |
| **Commands & Completion** | `kerm-chat-core::command` (domain `COMMAND_SPECS` without i18n keys including `/pin` and `/pins`|`/pinned`, domain `SlashCommand`, `ParsedInput`, `is_persistable_command`, `parse_input` including `/shortcuts` alias and `/online`/`/away`/`/dnd`/`/offline` quick presence shortcuts, `ServerCommand` with `hint`/`description`, `WEB_ONLY_SERVER_COMMANDS`, `AUTOCOMPLETE_HIDDEN_SERVER_COMMANDS`, `is_execution_blocked_web_only`, `is_hidden_from_autocomplete`, `normalize_server_commands`, `CompletionContext`, `SlashCompletion`, `complete_command_names_with_server`, `complete_domain_arg`, `complete_slash`, plus `command::inline` for diacritic-normalized `@mention` (`complete_mentions`), `~channel` (`complete_channels`), and `:emoji:`/custom-emoji completion) | TUI-only commands (`/theme`, `/keymap`, `/mouse`), `help_modal.cmd_*` i18n key mapping, `/` completion detail bar (`hint`/`description`), debounced server `@` user search, terminal sanitization wrapper on inline completions, inline `TextArea` token replacement, & ghost-text rendering |
| **Composer Validation** | `kerm-chat-core::validation` (`DEFAULT_MAX_POST_SIZE`, `POST_LENGTH_WARNING_REMAINING`, `NOTIFY_ALL_MEMBERS_THRESHOLD`, `PostLengthStatus`, `check_post_length`, `BroadcastMention`, `detect_broadcast_mentions`, `channel_requires_broadcast_confirm`) | Live composer character counter (`ui/composer.rs`), `@all`/`@channel`/`@here` broadcast confirmation modal (`ui/broadcast_confirm.rs`) |
| **Markdown & Text Prep** | `kerm-chat-core::markdown` (`prepare_chat_markdown`, `prepare_formatted_chat_markdown`, `escape_chat_markdown_extensions`, `preserve_chat_newlines`, `strip_markdown_to_plain_text`) | `format.rs` (applies `kerm_tui::format_multiline_text` terminal cell-width sanitization before delegating to `kerm_chat_core::markdown`), localized `presence_label`, timestamps |
| **Reactions & Typing** | `kerm-chat-core::reactions` (`QUICK_REACTIONS`, `KCHAT_SYSTEM_EMOJIS`, `ReactionCandidate`, `filtered_reactions_for_post`, `ReactionSummary`, `aggregate_reactions`), `kerm-chat-core::typing` (`TYPING_INDICATOR_TTL`, `TYPING_SEND_THROTTLE`, `TypingTracker`) | Terminal glyph sanitization in `state/reactions.rs`, Ratatui pill rendering in `ui/message_attachments.rs`, localized `format_typing_indicator` |
| **Sidebar & Mute** | `kerm-chat-core::sidebar` (`ChannelSection`, `SidebarBuildContext`, `partition_sidebar_channels`, `section_for_channel`, `ordered_categories`, `is_channel_muted`, `push_channel_section`, `sidebar::mute` using `kerm_chat_core::lookup` directly for `resolve_mute_target`, `selected_sidebar_mute_target`, `blocking_muted_category`) | `AppState` collapse/selection state (`state/sidebar.rs`, `state/sidebar_sections.rs`), `action/mute.rs` TEA effects & localized banners, Ratatui sidebar rendering |
| **Messages & Post Stream** | `kerm-chat-core::messages` (`PostBuffer` pagination/merge with ephemeral retention/edit metadata preservation/pin toggling (`set_pinned`)/delete/reactions/read receipts skipping ephemeral posts, `build_ephemeral_command_post`, `AuthorGroupKey` 5-min window never grouping ephemeral posts, `AuthorKind`, `ResolvedAuthor`, `post_is_bot`, `resolve_author`, `post_has_renderable_extras`, `attachment_is_renderable`, `AttachmentColor` / `parse_attachment_color`) | `MessageStreamState` viewport/scroll/render cache (`state/stream.rs`, `state/posts.rs`, `state/post_nav.rs`), Ratatui stream/message/webhook rendering (`ui/stream.rs`, `ui/message_item.rs`, `ui/webhook_attachments.rs`) |
| **Threads & Threads Inbox** | `kerm-chat-core::thread` (`ThreadSession`, `LoadedThreadPage`, `InFlightThreadReply`, `ThreadUpsertOutcome`, pagination/merge/jump-select budget/read watermark `last_marked_read_at`), `kerm-chat-core::threads_view` (`ThreadsInbox`, `ThreadsLoadPhase`, `ThreadReadOutcome`, optimistic read/unread/unfollow mutations, `thread_is_unread`, `thread_read_timestamp_ms`) | `ThreadState` composer/`TextArea`/stream scroll (`state/thread.rs`, `action/thread.rs`), `ThreadsViewState` list selection/scroll (`state/threads_view.rs`, `action/threads_view/*`), localized thread banners & Ratatui rendering |
| **Drafts, Scheduled & Reminders** | `kerm-chat-core::drafts` (`DraftStore` CRUD, `protected_channel_draft`, `DraftClearPolicy`, `DraftSyncAction`, descending `update_at` sorting), `kerm-chat-core::scheduled` (`ScheduledPostEntry`, `ScheduledStore`, `SchedulePreset`, `build_schedule_presets`, `parse_schedule_time`, `parse_schedule_command_arg`), `kerm-chat-core::reminders` (`ReminderEntry`, `parse_planned_at_ms`, `sort_reminders`, `parse_custom_reminder_secs`, `parse_custom_reminder_secs_now`) | `TextArea` composer restore/clear (`state/drafts.rs`), `DraftsViewState`, `ScheduleModalState`, `RemindPickerState` & `RemindersModalState` (`state/{drafts_view,schedule_modal,remind_picker,reminders_modal}.rs`), TEA effect dispatch & localized notices (`action/{drafts,drafts_view,schedule_modal,remind_picker,reminders_modal}.rs`) |
| **Lookup & Custom Status** | `kerm-chat-core::lookup` (`find_channel_by_query`, `find_dm_by_user`, `find_custom_category_by_query`, `find_server_by_query`, `filtered_switcher_entries`, `DmCandidate`, `SwitcherItem`, `dm_picker_candidates`, `filtered_switcher_items`, `SavedPostLookupContext`, `filtered_saved_posts`, `ordered_pinned_posts`, `ordered_posts_from_list`, `channel_display_label`/`target`, `post_author_label`, `parse_custom_status_arg`) | Modal focus/selection/scroll (`state/lookup.rs`, `state/dm_picker.rs`, `state/search.rs`), `/status` command dispatch & localized errors (`action/status_cmd.rs`) |
| **Permalinks & Jump Resolution** | `kerm-chat-core::permalink` (`build_post_permalink`, `LocalPermalinkContext`, `collect_permalink_targets` local `/pl/<uuid>` → `Embed` upgrade, `PermalinkJumpPlan`, `ResolvedJumpTarget`, `plan_permalink_jump`, `resolve_post_jump_target`, `placeholder_root_post`) | Jump navigation effects, post-items picker overlay, focus/scroll & localized banners (`action/jump.rs`) |
| **Attachments & Media** | `kerm-chat-core::attachments` (`PendingAttachment`, `AttachmentSource`, `AttachmentError`, `AttachmentSizeError`, `parse_dropped_file_path`, `read_clipboard_image`, `ClipboardImageError`, `attachments::decoder` (`decode_image_frames` for PNG/JPEG/GIF/WebP, `DecodedImageFrame` wrapping `kerm_app::media::RgbaFrame { width, height, rgba }`), plus path-completion, post-media (`is_image_file`, `is_text_file`), and open/save helpers) | `runtime/hd_preview.rs` (Kitty/Sixel/Halfblocks terminal encoding) |
| **TEA State, Actions, Reducers & Async Runtime** | Domain loaders, snapshots & concurrency sync primitives | `AppState`, `action/*` (including `action/params.rs` TEA effect payload structs & `SendAttachmentsParams`), and `runtime/*` (Crossterm event loop, `FrameFixes`, `render_fix.rs`, `meet_launch.rs` TUI suspend/resume) |
| **Formatting & i18n** | Locale-agnostic domain values (`TypingIndicator`, `SidebarSectionTitle`, `AuthorKind`, `ResolvedAuthor`, typed errors) | `format.rs`, `i18n.rs`, `locales/{en,fr}.toml`, `ui/*` |

---

## 4. Verification Gates

See [`AGENTS.md` §3 (Verification Gates)](../../../AGENTS.md#3-verification-gates-definition-of-done) for the authoritative suite of formatting, lint, doc, boundary, test, supply-chain, and DRY checks.
