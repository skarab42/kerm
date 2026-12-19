# kerm Architecture

## 1. 3-Layer Workspace Layout

`kerm` is organized as a scalable 3-layer Cargo workspace (`core` → `services` → `apps`) to enforce SRP, keep domain logic testable without a terminal, maximize code reuse across multiple TUIs, and minimize incremental rebuild times:

```text
kerm/
├── .cargo/config.toml              # global-min-publish-age = "7 days", cargo aliases
├── .github/workflows/ci.yml        # Windows, macOS, and Linux CI matrix (fmt, clippy, doc, test, dry, deny)
├── .github/workflows/release-plz.yml # Automated v0.1.x Release PRs, CHANGELOG.md & tag pushes
├── .github/workflows/release.yml   # cargo-dist multi-OS binaries & shell/PowerShell installers (v* tags)
├── Cargo.toml                      # workspace manifest, strict lints, shared dependencies
├── clippy.toml                     # complexity & function-length thresholds
├── deny.toml                       # cargo-deny license, advisory & duplicate checks
├── dist-workspace.toml             # cargo-dist targets, installers & Linux apt dependencies
├── release-plz.toml                # workspace version_group, single v* tag & CHANGELOG.md config
├── rust-toolchain.toml             # pinned nightly toolchain (rustfmt + clippy)
├── rustfmt.toml                    # formatting rules
└── crates/
    ├── core/                       # Shared across ALL services & apps (locale-agnostic)
    │   ├── kerm-core/              # BearerToken, SecretStore, OS paths (config/data/cache), atomic/merge TOML helpers, HTTP helpers, rustls CryptoProvider policy, self-updater (`update`)
    │   ├── kerm-app/               # UI-agnostic app utilities shared across all kerm apps (theme palettes/registry/TOML scaffolding, `[ui]` UiPreferences/UiConfigStore, fuzzy search, emoji, completion, history, i18n helpers, file logging, Unicode-safe dates/text, OS clipboard/notify/launcher, RgbaFrame, BrandIcon matrices, UpdatePhase state machine — zero clap/ratatui/crossterm)
    │   └── kerm-tui/               # Terminal & CLI primitives (`clap` CommonCliArgs, `[tui]` config, Ratatui Theme adapter & widgets, Crossterm/KeymapPreset/keybinds, TerminalSession, terminal text sanitization, CLI update printer, OSC 8 hyperlinks, OSC 52/99/777/9/0, Halfblocks/Kitty/Sixel, VT100 FrameFixes); re-exports kerm-app
    ├── services/                   # Pure domain clients & headless engines (0 UI, 0 i18n)
    │   ├── kerm-chat-api/          # Pure HTTP client, domain types, PHP quirk deserializers
    │   ├── kerm-chat-core/         # Headless chat domain core (config, loaders incl. dm/meet, typed LoadErrorReason, pure media/RGBA decoder, domain & onboarding storage models, slash & inline command completion, chat Markdown prep, notifications policy/mentions/cooldown, Pusher v7 payload decoders & RealtimeSyncState, reactions, typing tracker, sidebar partitioning & /mute resolution, post buffer & author/attachment domain helpers, thread sessions & threads inbox, draft store & clear policy, fuzzy lookup & custom status parsing, local permalink upgrade & jump resolution, concurrency sync primitives)
    │   ├── kerm-chat-rt/           # Pusher v7 WebSocket client (equal-jitter reconnect backoff, Wake probe/backoff-interrupt, graceful close) & event decoder
    │   ├── kerm-meet-rt/           # Pure-Rust XMPP-over-WebSocket (RFC 7395), MUC & Jingle signaling
    │   └── kerm-meet-media/        # Pure-Rust WebRTC (str0m), TURN (turns TCP:443), Colibri SCTP, Opus 48 kHz, VP8 decode/encode, cpal audio & nokhwa webcam
    └── apps/                       # Dedicated TUI binaries (lib.rs + thin main.rs + locales/{en,fr}.toml)
        ├── kerm-chat/              # Team-chat TUI (TEA loop, widgets, keymap, i18n)
        └── kerm-meet/              # Live conferencing TUI (Lobby, Participants, VU meters, /audio, /camera, /notify, Video Stage + Local Preview, Room Chat)
```

### Dependency Direction

```text
crates/apps/kerm-chat (binary + lib)
 ├── kerm-core        (auth, secrets, config paths, HTTP helpers, rustls CryptoProvider policy — no UI)
 ├── kerm-tui         (semantic themes, shared TUI components, terminal/event/VT100 helpers — locale-agnostic; depends on kerm-core, kerm-app)
 ├── kerm-chat-api    (pure REST client; depends on kerm-core)
 ├── kerm-chat-core   (headless chat config, loaders, media decoder, domain models, command & inline completion, Markdown prep, notify policy, realtime decoders/sync, reactions, typing, sidebar, messages, thread/threads_view, drafts, lookup, permalink, concurrency sync; depends on kerm-core, kerm-app, kerm-chat-api)
 └── kerm-chat-rt     (Pusher v7 WebSocket with jittered backoff, Wake probe & graceful close; depends on kerm-core, kerm-chat-api)
```

- `kerm-core`, `kerm-app`, and `crates/services/*` have zero awareness of CLI parsing (`clap`), Ratatui, terminals, or locales.
- `kerm-tui` is strictly locale-agnostic: each binary in `crates/apps/*` owns its own `locales/{en,fr}.toml` and parity test.
- Each app in `crates/apps/*` exposes its entrypoint from `lib.rs` (via `app.rs`) with a thin `main.rs`, allowing clean integration testing and future composition into a unified multi-service launcher if desired.

---

## 2. Shared Configuration & Token Resolution (`kerm-core`)

All `kerm` TUIs share `<config_dir>/kerm/config.toml` with common `[ui]`, `[tui]`, and `[auth]` sections plus isolated per-service tables (`[chat]`, `[meet]`, `[drive]`, …), written atomically via temp-file rename:

```toml
[ui]
theme = "charm"
lang = "fr"
update_check = "daily" # "daily" | "weekly" | "startup" | "off"

[tui]
keymap = "default" # "default" | "vim" | "vscode"
mouse = true

[auth]
backend = "auto" # "auto" (default) | "keyring" | "env"

[chat]
workspace = "my-team"
```

Named custom user keymaps live in `<config_dir>/kerm/keymaps/*.toml` (loaded by `KeymapRegistry` alongside pure built-in presets; 3-layer cascade: `base` preset → `[common.*]` → `[<svc>.*]`; see [`docs/keybindings.md`](keybindings.md), [ADR 0001](adr/0001-keymap-architecture-and-boundaries.md), and [ADR 0003](adr/0003-named-custom-keymaps.md)). Custom user themes live in `<config_dir>/kerm/themes/*.toml` (loaded by `ThemeRegistry` alongside built-in presets; see [`docs/services/chat/ux.md`](services/chat/ux.md#1-design-direction--themes)). Update check cadence timestamps and pending post-update "What's New" release notes are atomically stored in `<data_dir>/update-state.json`. Set `KERM_CONFIG_DIR`, `KERM_DATA_DIR`, or `KERM_CACHE_DIR` to override the resolved config, data, or cache directory (useful for isolated profiles and cross-platform testing).

Token resolution for any service `<svc>` (e.g. `chat`, `meet`) follows strict precedence according to `[auth] backend`:
1. `KERM_<SVC>_API_TOKEN` environment variable (service-specific override).
2. `KERM_API_TOKEN` environment variable (shared default; falls back to legacy `IK_API_TOKEN`).
3. Local `.env` file (service-specific, then shared, then legacy).
4. OS keyring (`auto` / `keyring` backends: Windows Credential Manager, macOS Keychain, Linux Secret Service via D-Bus; service-specific key `KERM_<SVC>_API_TOKEN`, then shared `KERM_API_TOKEN` under service `"kerm"`).
5. User `<config_dir>/kerm/.env` (`0700` dir / `0600` file on Unix; read in `auto` and `env` modes, ignored in strict `keyring` mode). Saving to the OS keyring automatically removes the migrated key from `<config_dir>/kerm/.env` (deleting `.env` if empty while preserving unrelated keys).

---

## 3. Runtime & Concurrency Model (TEA)

Each TUI follows **The Elm Architecture (TEA)** over `tokio`:

1. **Event Loop (single UI task):** Receives `Action` values from a bounded `tokio::sync::mpsc` channel:
   - Terminal keyboard, mouse, paste, focus (`FocusGained`/`FocusLost`), and resize events (`crossterm::event::EventStream`).
   - Completed HTTP responses, fenced by generation and request IDs.
   - Live real-time events (when applicable, e.g. `kerm-chat-rt`).
   - Periodic tick (`150ms`) gated by `state.needs_tick()` (zero idle wakeups).
2. **Pure Reducer (`reduce(&mut state, action) -> Vec<Effect>`):**
   - Mutates `AppState` synchronously without blocking on I/O.
   - Returns declarative `Effect` values; fully unit-testable without a terminal or network.
3. **Effect Runner:** Spawns async tasks for each `Effect` and sends resulting `Action`s back into the `mpsc` channel.
4. **Renderer (`draw(frame, &state)`):** Pure projection into Ratatui widgets wrapped in DEC Mode 2026 synchronized output, using `kerm-tui`'s `TerminalSession` and unified `FrameFixes` VT100 post-passes (line-tail `EL`, split-pane re-anchors, and modal interior `ECH` + right-border re-anchors). Message and thread streams keep a measured line cache (`MessageRenderCache.line_offsets`) and render only the viewport slice of logical lines, so deep scrolling in long history never re-wraps off-screen lines per frame.

---

## 4. Adding a New Service TUI (Checklist)

To add a new service `<svc>` (e.g. `meet`, `drive`, `mail`):

1. **Specify protocol & UX:** Add `docs/services/<svc>/api.md` and `docs/services/<svc>/ux.md`.
2. **Service crate:** Create `crates/services/kerm-<svc>-api/` depending on `kerm-core` (zero UI, zero i18n, full unit + wire-fixture + HTTP tests).
3. **App crate:** Create `crates/apps/kerm-<svc>/` (`lib.rs` + `app.rs` + thin `main.rs` + `locales/{en,fr}.toml`) depending on `kerm-core`, `kerm-tui`, and `kerm-<svc>-api`. Reuse `kerm-tui`'s shared UI components (`render_app_shell`, `render_horizontal_divider`, `render_vertical_divider`, `render_centered_spinner`, `render_open_composer`, `render_completion_slot`, `render_ghost_text`, `render_input_box`, `render_modal_frame`, `render_modal_frame_with_padding`, `clear_overlay_rect`, `render_help_modal`, `Keymap`/`CommonKeymap`/`KeymapFile`, `KeymapPickerState`/`render_keymap_picker_modal`, `ThemeRegistry`, `ThemePickerState`/`render_theme_picker_modal`, `NotifySettingsState`/`render_notify_settings_modal`, `UpdateModalState`/`WhatsNewModalState`, `render_banner_toast`, `build_responsive_help_bar`, `build_help_bar_line`, `InputHistory`, fuzzy slash-command and inline `@mention`/`:emoji:` token completion (`detect_inline_token`, `replace_inline_token`, `InlineCycleState`), `map_terminal_event`, `FrameFixes`, and emoji/text/time helpers) rather than duplicating chrome.
4. **Register internal deps:** Add `kerm-<svc>-api` to `[workspace.dependencies]` in root `Cargo.toml` (workspace members already glob `crates/{core,services,apps}/*`).
5. **Verify:** Pass `cargo fmt`, `cargo clippy`, `cargo doc` (`RUSTDOCFLAGS="-D warnings"`), `cargo test`, and `cargo deny check`.

---

## 5. Adopted Crates (Build vs. Reuse)

| Responsibility | Crate | Notes |
| --- | --- | --- |
| TUI framework & backend | `ratatui` + `crossterm` | Cross-platform (Windows, Linux, macOS). |
| Keybinding dispatch & chords | `keybinds` | Multi-key chord matching and key-sequence parsing powering `kerm-tui::keymap`. |
| Clipboard text copy | `arboard` + OSC 52 | Native OS clipboard (`arboard` w/ Wayland data-control) paired with OSC 52 (`tmux` passthrough). |
| Terminal & OS notifications | `notify-rust` + OSC 99/777/9/0 | Hybrid `kerm-tui::notify` engine (OSC 99/777/9 w/ `tmux` passthrough, native OS via `notify-rust` on a dedicated thread, `BEL`, and `OSC 0` tab title). |
| Markdown rendering, syntax highlighting & URL detection | `tui-markdown` + `syntect` (`regex-fancy`) + `linkify` | Shared `kerm-tui::render_markdown` semantic stylesheet (`NO_COLOR`-safe) with pure-Rust foreground-only fenced code block highlighting (`base16-ocean.dark` / `InspiredGitHub`) and `kerm-app::url` HTTP(S) autolinking & extraction. |
| Multi-line composer | `ratatui-textarea` | Cursor, editing shortcuts, undo/redo, multi-line input. |
| Emoji `:shortcode:` lookup | `emojis` | Complete Unicode table + shortcode resolution. |
| Fuzzy search & completion | `nucleo-matcher` | Smart-case, Unicode-normalized fuzzy matching owned by `kerm-app` (`FuzzyMatcher`/`FuzzyQuery`, re-exported by `kerm-tui`). |
| Async runtime | `tokio` | `mpsc` channels, timers, async I/O. |
| HTTP client | `reqwest` (`rustls`) | Zero OpenSSL dependency on Windows. |
| WebSocket client | `tokio-tungstenite` (`rustls`) | Backing transport for `kerm-chat-rt` and `kerm-meet-rt`. |
| WebRTC & TURN relay | `str0m` (`rust-crypto`) + `turn-client-rustls` | Pure-Rust Sans-IO ICE/DTLS-SRTP + RFC 8656 `turns` TCP:443 relay. |
| Audio I/O & Opus codec | `cpal` + `opus1` | Cross-platform audio capture/playback and pure-Rust 48 kHz Opus VoIP codec. |
| Video codec (VP8) & capture | `vp8-decoder`, `vp8-encoder`, `nokhwa` | Pure-Rust RFC 6386 VP8 decode/encode (zero C deps) + cross-platform native webcam capture (MSMF/V4L2/AVFoundation) with `zune-jpeg` MJPEG decoding. |
| Serialization | `serde` + `serde_json` | Paired with small custom deserializers where needed. |
| Dates & timestamps | `jiff` | IANA timezone & DST-aware formatting for `HH:MM`, date separators, and local timestamps. |
| CLI parsing | `clap` (`derive`) | CLI flags and help output. |
| Internationalization | `rust-i18n` + `sys-locale` | Compile-time TOML translations (`en`, `fr`) in app crates only. |
| Error handling | `thiserror` (libs) / `color-eyre` (apps) | Typed library errors, clean panic/error reports in binaries. |
| OS keyring storage | `keyring-core` + native stores | Windows Credential Manager (`windows-native-keyring-store`), macOS Keychain (`apple-native-keyring-store`), and pure-Rust Linux Secret Service (`secret-service` 6.0 over `zbus` 6). |
| Self-update & archives | `self-replace`, `sha2`, `semver`, `tar`, `lzma-rust2`, `zip` | Pure-Rust SHA-256-verified self-updater (`kerm-core::update`). |
| Logging | `tracing` + `tracing-appender` | Writes structured logs to file via `kerm-app::logging` (re-exported by `kerm-tui`). |

---

## 6. Supply-Chain & Quality Guardrails

- **7-Day Dependency Cooldown:** Enforced via `.cargo/config.toml` (`global-min-publish-age = "7 days"`).
- **Static Analysis & Auditing:** Strict `clippy` (`all`, `pedantic`, `nursery`, `cargo`, `unwrap_used`, `expect_used`, `panic`, `allow_attributes`, `cognitive_complexity <= 10`, `too_many_lines <= 50`) and `cargo-deny`.
- **Overflow Safety:** `overflow-checks = true` enabled in both `dev` and `release` profiles.
