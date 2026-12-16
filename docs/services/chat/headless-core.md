# Headless Chat Core (`kerm-chat-core`) — Architecture & Module Ownership

> **Related ADR:** [ADR 0002: Workspace Boundaries & Headless Chat Core](../../adr/0002-headless-chat-core.md)

---

## 1. Goals & Non-Goals

### Goals

1. Extract **UI-agnostic shared app utilities** (`crates/core/kerm-app`) from `crates/core/kerm-tui` so domain crates never transitively depend on `ratatui` or `crossterm`.
2. Extract a **100% UI-agnostic, locale-agnostic chat domain crate** (`crates/services/kerm-chat-core`) from `crates/apps/kerm-chat` owning domain models, loaders, attachments + clipboard capture, slash-command parsing + completion, config, onboarding, and effect params.
3. Preserve **100% behavioral parity** in `kerm-chat` with zero regressions.
4. Keep every workspace layer small, independently testable without a terminal, and green on all verification gates (`fmt`, `clippy`, `doc`, `test`, `deny`, `dry4rust`, `jscpd`).

### Non-Goals

- Changing any kChat REST/Pusher wire protocol behavior or user-facing `kerm-chat` UX.
- Refactoring `kerm-meet` (it continues depending on `kerm-tui`, which re-exports `kerm-app` primitives seamlessly).
- Introducing speculative or unused state/reducer scaffolding inside `kerm-chat-core` (YAGNI).

---

## 2. Crate Dependency Graph

```text
crates/core/
 ├── kerm-core          (auth, keyring, config paths, HTTP/TLS, self-updater — unchanged)
 ├── kerm-app           (UI-agnostic app utilities — cli/UiConfigStore, clipboard,
 │                       completion, emoji, fuzzy, history, i18n, logging, media::RgbaFrame,
 │                       notify::send_native_os_notification, os, presets, text)
 └── kerm-tui           (depends on kerm-core + kerm-app; ratatui, crossterm, keybinds,
                         ratatui-textarea, tui-markdown, FrameFixes, OSC, Kitty/Sixel/Halfblocks,
                         Theme/ThemeRegistry)

crates/services/
 ├── kerm-chat-api      (unchanged — depends on kerm-core)
 ├── kerm-chat-rt       (unchanged — depends on kerm-core, kerm-chat-api)
 └── kerm-chat-core     (depends on kerm-core, kerm-app, kerm-chat-api — owns attachments,
                         command, config, domain, loader, model, onboarding, params;
                         ZERO ratatui/crossterm/kerm-tui/rust_i18n)

crates/apps/
 └── kerm-chat          (TUI shell: ratatui views, TextArea, Keymap, mouse hit-testing,
                         TEA loop, locales/{en,fr}.toml; depends on kerm-chat-core + kerm-tui)
```

### Strict Dependency Invariants

- `cargo tree -p kerm-app` MUST NOT contain `ratatui`, `ratatui-textarea`, `crossterm`, `keybinds`, or `tui-markdown`.
- `cargo tree -p kerm-chat-core` MUST NOT contain `ratatui`, `ratatui-textarea`, `crossterm`, `kerm-tui`, or `rust-i18n`.
- `kerm-core` MUST NOT gain any new dependencies.

---

## 3. Detailed Module Ownership Map

### 3.1 `kerm-tui` → `kerm-app` Extraction

| Module / Symbols | Destination | Notes |
| --- | --- | --- |
| `fuzzy` (`FuzzyMatcher`, `FuzzyQuery`) | `kerm-app::fuzzy` | Pure `nucleo-matcher` wrapper. |
| `emoji` (`replace_shortcodes`, `resolve_shortcode_glyph`, `format_inline_text`, `format_multiline_text`) | `kerm-app::emoji` | Pure `emojis` wrapper. |
| `completion` (`CommandDef`, `CompletionVisibility`, `SlashInput`, `SlashCompletion`, `InlineToken`, `InlineTriggerKind`, `InlineCycleState`, `detect_inline_token`, `parse_slash_input`, `dispatch_slash_completion`, …) | `kerm-app::completion` | Pure string/token logic. `replace_inline_token`, `active_inline_token`, `apply_inline_tab_completion`, and `complete_theme_arg` remain in `kerm-tui::completion` (coupled to `ratatui-textarea` / `ThemeRegistry`). |
| `history` (`InputHistory`) | `kerm-app::history` | Pure ring/cursor history. |
| `i18n` (`FALLBACK_LOCALE`, `SUPPORTED_LOCALES`, `detect_locale`, `normalize_locale`, `extract_toml_keys`) | `kerm-app::i18n` | Locale detection & TOML parity helper. |
| `logging` (`tracing-appender` file logger) | `kerm-app::logging` | Shared file logging across `kerm` apps. |
| `cli` (`CommonCliArgs`, `UiConfigStore`, `UiPreferences`) | `kerm-app::cli` | Shared `config.toml` `[ui]` persistence and common CLI flags. |
| `text` (`format_date`, `format_hhmm`, `init_local_offset`, `sanitize_multiline_text`, `sanitize_pasted_text`, `sanitize_terminal_text`, `with_timezone_override`) | `kerm-app::text` | `shorten_path_display` and `truncate_to_width` remain in `kerm-tui::text` (coupled to terminal width / `ratatui` display helpers). |
| `clipboard::write_os_clipboard` | `kerm-app::clipboard` | `arboard` OS clipboard; OSC 52 (`write_osc52_clipboard`) stays in `kerm-tui::clipboard`. |
| `notify::send_native_os_notification` | `kerm-app::notify` | `notify-rust` OS notification; `send_desktop_notification`, OSC 99/777/9/0 & `BEL` stay in `kerm-tui::notify`. |
| `os` (`open_file_in_os`, `open_target_in_os`) | `kerm-app::os` | OS launcher (`open`/`xdg-open`/`cmd`). |
| `media` (`RgbaFrame { width, height, rgba }`) | `kerm-app::media` | Shared decoded RGBA8 image/video frame primitive (re-exported by `kerm-tui::graphics`). |
| `presets` (`ThemePreset`, `KeymapPreset`, `join_preset_names`, `parse_preset_name`, `wrap_index`) | `kerm-app::presets` | `Theme` and `ThemeRegistry` remain in `kerm-tui::theme`. |
| `terminal`, `graphics`, `keymap` (`keybinds`/`crossterm`), `components/*`, `text_wrap`, `theme` (`Theme`/`ThemeRegistry`) | **Stays in `kerm-tui`** | Terminal-only primitives. |

> **Compatibility:** `kerm-tui` re-exports moved symbols from `kerm-app` so `kerm-meet` compiles with zero churn.

---

### 3.2 `kerm-chat` → `kerm-chat-core` vs `kerm-chat` (TUI)

| Layer | `kerm-chat-core` | `kerm-chat` (TUI) |
| --- | --- | --- |
| **Config** | `kerm-chat-core::config` (`UserConfig`, `ConfigStore`, `NotificationConfig`, `NotifyMode`) | CLI flag wiring (`cli.rs`), `app.rs` |
| **Loaders** | `kerm-chat-core::loader` (all 9 submodules: `channels`, `drafts`, `errors`, `files`, `posts`, `search`, `status`, `threads`, `workspace_target`, plus typed `LoadError` / `LoadErrorKind` / `LoadErrorReason`) | Localized error formatting (`i18n.rs`) |
| **Domain Models, Onboarding & Params** | `kerm-chat-core::domain` (`ChannelEntry`, `SidebarSectionTitle`, `SidebarHeader`, `SidebarRow`, `SidebarMuteTarget`, `DraftKey`, `DraftEntry`, `TypingIndicator`, `MainView`, `ThreadsFilter`, `LoadStatus`, `Screen`, `LoadedPostPage`, `EditingPost`, `PaginationState`, `RealtimeSyncState`, `MutedVisibility`), `kerm-chat-core::model` (`WorkspaceSnapshot`, `DraftClearPolicy`, `dm_peer_id`), `kerm-chat-core::onboarding`, `kerm-chat-core::params` (20 effect payload structs) | TUI-only view types (`LayoutRegions`, `MessageRenderCache`, `MouseCapture`, `TextArea` buffers, modals) |
| **Commands & Completion** | `kerm-chat-core::command` (`COMMAND_SPECS`, `SlashCommand`, `ParsedInput`, `is_persistable_command`, `parse_input`, `CompletionContext`, `SlashCompletion`, `complete_slash`) | Inline `TextArea` token replacement (`command/inline_complete.rs`) & ghost-text rendering |
| **Attachments & Media** | `kerm-chat-core::attachments` (`PendingAttachment`, `AttachmentSource`, `AttachmentError`, `AttachmentSizeError`, `parse_dropped_file_path`, `read_clipboard_image`, `ClipboardImageError`, `attachments::decoder` (`decode_image_frames`, `DecodedImageFrame` wrapping `kerm_app::media::RgbaFrame { width, height, rgba }`), plus path-completion, post-media, and open/save helpers) | `runtime/hd_preview.rs` (Kitty/Sixel/Halfblocks terminal encoding) |
| **TEA State, Actions, Reducers & Async Runtime** | Domain/effect payloads & loaders | `AppState`, `action/*`, and `runtime/*` (Crossterm event loop, `FrameFixes`, `render_fix.rs`, `meet_launch.rs`) |
| **Formatting & i18n** | Locale-agnostic domain values (`TypingIndicator`, `SidebarSectionTitle`, typed errors) | `format.rs`, `i18n.rs`, `locales/{en,fr}.toml`, `ui/*` |

---

## 4. Verification Gates

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
$env:RUSTDOCFLAGS="-D warnings"; cargo doc --workspace --no-deps --all-features --locked
cargo test --workspace --locked
cargo deny check
cargo dry4rust check --path . --exclude target --exclude tests --exclude tests.rs --exclude-tests --min-lines 6 --threshold 0.80 --baseline .dry4rust-baseline.json --max-exact 0 --max-near 0
npx --yes jscpd crates
```
