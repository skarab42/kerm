# ADR 0002: Workspace Boundaries & Headless Chat Core

**Status:** Accepted

## Context

`kerm` ships terminal applications (`kerm-chat`, `kerm-meet`) built on a 3-layer workspace (`crates/core/*` → `crates/services/*` → `crates/apps/*`). While `kerm-core` and `crates/services/*` (`kerm-chat-api`, `kerm-chat-rt`, `kerm-meet-rt`, `kerm-meet-media`) are strictly UI-agnostic and locale-agnostic, two architectural couplings had accumulated as `kerm-chat` grew:

1. `crates/core/kerm-tui` mixed terminal-specific rendering (`ratatui`, `crossterm`, `ratatui-textarea`, `keybinds`, `tui-markdown`, VT100 `FrameFixes`, OSC sequences) with general-purpose application utilities (fuzzy matching, emoji shortcodes, slash/inline token parsing, input history, file logging, OS clipboard/launcher, `RgbaFrame`, shared CLI/UI config).
2. `crates/apps/kerm-chat` housed all chat domain logic (config, API loaders, typed error handling, attachment validation/decoding, domain & onboarding models, effect payloads, slash-command parsing & completion) alongside Ratatui widgets, Crossterm input handling, and localized copy (`rust_i18n::t!`).

Keeping domain logic testable without a terminal, preserving fast incremental rebuilds, and sharing clean UI-agnostic utilities across all `kerm` applications requires an explicit boundary between:

1. UI-agnostic application utilities (`crates/core/kerm-app`).
2. Terminal rendering & input primitives (`crates/core/kerm-tui`).
3. Headless, locale-agnostic chat domain logic (`crates/services/kerm-chat-core`).
4. The thin terminal presentation shell (`crates/apps/kerm-chat`).

## Decision

1. **Split UI-Agnostic App Utilities Out of `kerm-tui` into `crates/core/kerm-app`:**
   - `kerm-core` remains strictly minimal (auth, keyring, config paths, HTTP/TLS, self-updater) so pure protocol crates (`kerm-chat-api`, `kerm-meet-media`) keep a tiny dependency graph.
   - `crates/core/kerm-app` owns shared **non-terminal** application primitives: `cli` (`CommonCliArgs`, `UiConfigStore`, `UiPreferences`), `clipboard` (`write_os_clipboard` via `arboard`), `completion` (slash/inline token parsing), `emoji`, `fuzzy` (`nucleo-matcher`), `history` (`InputHistory`), `i18n` helpers, `logging` (`tracing-appender`), `media` (`RgbaFrame`), `notify` (`send_native_os_notification` via `notify-rust`), `os` (`open_file_in_os`, `open_target_in_os`), `presets` (`ThemePreset`, `KeymapPreset`), and `text` (time/date formatting via `jiff`, sanitization).
   - `crates/core/kerm-tui` depends on `kerm-app`, re-exports shared primitives where convenient for TUI callers, and retains terminal-specific code (`ratatui`, `crossterm`, `ratatui-textarea`, `keybinds`, `tui-markdown`, VT100 `FrameFixes`, OSC 52/99/777/9/0, Kitty/Sixel/Halfblocks, `Theme`/`ThemeRegistry`, `shorten_path_display`, and `replace_inline_token`).

2. **Extract a Strictly Headless, Locale-Agnostic `crates/services/kerm-chat-core`:**
   - **Zero** `ratatui`, `ratatui-textarea`, `crossterm`, `kerm-tui`, or `rust_i18n` dependencies.
   - Depends on `kerm-core`, `kerm-app`, `kerm-chat-api`, and pure Rust/Tokio crates (`directories`, `gif`, `jiff`, `serde`, `serde_json`, `tokio`, `tracing`, `uuid`, `zune-jpeg`, `zune-png`).
   - Owns `attachments` (validation, path completion, post media helpers, OS clipboard image capture, pure-Rust RGBA decoding into `kerm_app::media::RgbaFrame`), `command` (slash-command registry, parser, and fuzzy argument completion), `config`, `domain`, `loader`, `model`, `onboarding`, and `params`.

3. **Keep Core Strictly Locale-Agnostic via Typed Notices & Errors:**
   - Consistent with workspace i18n invariants, `kerm-chat-core` never calls `rust_i18n::t!`.
   - Loaders, attachments, and domain models emit typed, locale-agnostic values (`LoadErrorReason`, `AttachmentError`, `ImageDecodeError`, `FileSaveError`, `ClipboardImageError`, `TypingIndicator`, `SidebarSectionTitle`).
   - `crates/apps/kerm-chat` maps typed errors and domain labels to localized copy via `rust_i18n::t!` in `i18n.rs`.

4. **Keep Terminal View State & Input Buffers in `crates/apps/kerm-chat`:**
   - Rendering caches (`MessageRenderCache`, `LayoutRegions`), terminal toggles (`MouseCapture`, `GraphicsProtocol`), text editors (`ratatui_textarea::TextArea`), keymaps, and modal layout geometry remain in `crates/apps/kerm-chat`.

## Alternatives Rejected

- **Putting UI-agnostic app utilities directly into `kerm-core`:** Rejected because pure service/protocol crates (`kerm-chat-api`, `kerm-meet-rt`, `kerm-meet-media`) depend on `kerm-core` and should not pull `arboard`, `notify-rust`, `nucleo-matcher`, `emojis`, or `jiff`.
- **Embedding `rust_i18n::t!` inside `kerm-chat-core`:** Rejected because it violates the workspace invariant that `crates/core/*` and `crates/services/*` are strictly locale-agnostic, and makes unit assertions brittle across locales.
- **Keeping all chat domain logic inside `crates/apps/kerm-chat`:** Rejected because mixing domain loaders, media decoding, and command parsing with Ratatui rendering slows incremental builds, weakens SRP boundaries, and makes domain logic harder to test in isolation.

## Consequences

- `kerm-app` and `kerm-chat-core` provide clean, terminal-independent, locale-agnostic boundaries with fast isolated unit tests.
- `kerm-meet` and future `kerm` terminal apps can reuse `kerm-app` directly (or via `kerm-tui` re-exports) and follow the same `<svc>-core` extraction pattern whenever their domain layer grows.
- Workspace `cargo deny check`, `cargo clippy --workspace --all-targets --all-features`, and DRY gates continue to enforce uniform quality across all layers.
