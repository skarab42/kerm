# kerm Architecture

## 1. 4-Layer Workspace Layout

`kerm` is organized as a scalable 4-layer Cargo workspace (`core` → `services` / `ui` → `apps`) to enforce SRP, keep domain logic 100% headless and testable without a UI, isolate shared presentation toolkits, and minimize incremental rebuild times:

```text
kerm/
├── .cargo/config.toml              # global-min-publish-age = "7 days", cargo aliases
├── .github/workflows/ci.yml        # Windows, macOS, and Linux CI matrix (fmt, clippy, doc, xtask, test, dry, deny)
├── .github/workflows/release-plz.yml # Automated v0.1.x Release PRs, CHANGELOG.md & tag pushes
├── .github/workflows/release.yml   # cargo-dist multi-OS binaries & shell/PowerShell installers (v* tags)
├── Cargo.toml                      # workspace manifest, strict lints, shared dependencies
├── clippy.toml                     # complexity & function-length thresholds
├── deny.toml                       # cargo-deny license, advisory & duplicate checks
├── dist-workspace.toml             # cargo-dist targets, installers & Linux apt dependencies
├── release-plz.toml                # workspace version_group, single v* tag & CHANGELOG.md config
├── rust-toolchain.toml             # pinned nightly toolchain (rustfmt + clippy)
├── rustfmt.toml                    # formatting rules
├── xtask/                          # zero-coupling workspace tooling (`cargo xtask check`, `cargo xtask studio`, optional `--features tui-pilot` interactive PTY visual inspector)
├── tools/                          # non-released local dev tools (`Layer::DevTool`, `version = "0.0.0"`, `publish = false`, `dist = false`)
│   ├── kerm-chat-mock/             # Local in-memory kChat v4 REST + Pusher v7 mock server (offline dev, E2E TUI tests, studio captures)
│   └── kerm-meet-mock/             # Local in-memory RFC 7395 XMPP-over-WebSocket + MUC mock server (offline dev, E2E TUI tests, studio captures)
└── crates/
    ├── core/                       # 100% headless, UI-agnostic, locale-agnostic foundation
    │   ├── kerm-core/              # Auth, SecretStore, OS paths, atomic TOML helpers, HTTP/rustls policy, kMeet handoff, self-updater
    │   └── kerm-app/               # UI-agnostic app utilities shared across all kerm apps (zero clap/ratatui/termina; see headless-core.md)
    ├── services/                   # Pure domain clients & headless engines (0 UI, 0 i18n)
    │   ├── kerm-chat-api/          # Pure HTTP client, domain types, PHP quirk deserializers
    │   ├── kerm-chat-core/         # Headless chat domain core (config, loaders, models, completion, sync/fencing; see headless-core.md)
    │   ├── kerm-chat-rt/           # Pusher v7 WebSocket client (jittered reconnect backoff, Wake probe, graceful close) & event decoder
    │   ├── kerm-meet-rt/           # Pure-Rust XMPP-over-WebSocket (RFC 7395), MUC & Jingle signaling, plus `meet_api`
    │   └── kerm-meet-media/        # Pure-Rust WebRTC (str0m), TURN (turns TCP:443), Colibri SCTP, Opus 48 kHz, VP8, cpal audio & nokhwa webcam
    ├── ui/                         # Shared presentation toolkits (locale-agnostic, 0 services/*)
    │   └── kerm-tui/               # Terminal & CLI primitives (`clap`, Ratatui widgets, Termina/keymaps, OSC/graphics, VT100 FrameFixes); re-exports kerm-app
    └── apps/                       # Dedicated app binaries (lib.rs + thin main.rs + locales/{en,fr}.toml)
        ├── kerm-chat/              # Team-chat TUI (TEA loop, widgets, keymap, i18n)
        └── kerm-meet/              # Live conferencing TUI (Lobby, Participants, VU meters, /audio, /camera, /notify, Video Stage + Local Preview, Room Chat)
```

### Dependency Direction

```text
crates/apps/kerm-chat (binary + lib)
 ├── kerm-core        (auth, secrets, config paths, HTTP helpers, rustls CryptoProvider policy — no UI)
 ├── kerm-tui         (semantic themes, shared TUI components, terminal/event/VT100 helpers — locale-agnostic; depends on kerm-core, kerm-app)
 ├── kerm-chat-api    (pure REST client; depends on kerm-core)
 ├── kerm-chat-core   (headless chat domain engine; depends on kerm-core, kerm-app, kerm-chat-api, kerm-chat-rt; see docs/services/chat/headless-core.md)
 └── kerm-chat-rt     (Pusher v7 WebSocket with jittered backoff, Wake probe & graceful close; depends on kerm-core, kerm-chat-api)
```

- `crates/core/*` (`kerm-core`, `kerm-app`) and `crates/services/*` are 100% headless and locale-agnostic: zero awareness of CLI parsing (`clap`), UI toolkits (`ratatui`, `termina`), or `rust-i18n`. `kerm-core` has zero internal dependencies, and `services/*` may depend only on `core/*` and same-domain `services/*`.
- `crates/ui/*` (starting with `kerm-tui`, cleanly extensible to future UI toolkits or frontends) isolates shared, locale-agnostic presentation primitives depending only on `core/*` and `ui/*` (zero `services/*`, zero `rust-i18n`).
- `crates/apps/*` assemble `core/*`, `services/*`, and `ui/*`, owning their own `locales/{en,fr}.toml` and parity tests. Each app exposes its entrypoint from `lib.rs` (via `app.rs`) with a thin `main.rs`, allowing clean integration testing and future composition into a unified multi-service launcher if desired.
- `tools/*` (`Layer::DevTool`, `version = "0.0.0"`, `publish = false`, `dist = false`) host non-released developer tools and mock servers (`kerm-chat-mock`, `kerm-meet-mock`). They may depend on `core/*`, `services/*`, and `ui/*`, but no product crate or `xtask` may depend on `tools/*` (and dev tools do not depend on each other).

---

## 2. Shared Configuration & Token Resolution (`kerm-core`)

All `kerm` TUIs share `<config_dir>/kerm/config.toml` with common `[ui]`, `[tui]`, and `[auth]` sections plus isolated per-service tables (`[chat]`, `[meet]`, `[drive]`, …), updated atomically via temp-file rename (`write_toml_section`, `merge_toml_section`, and `replace_toml_subsection`):

```toml
[ui]
theme = "kerm"
theme_auto = true # automatic DEC Mode 2031 light/dark switching (omitted when true)
lang = "fr"
update_check = "daily" # "daily" | "weekly" | "startup" | "off"
reduced_motion = false

[tui]
keymap = "default" # "default" | "vim" | "vscode"
mouse = true

[auth]
backend = "auto" # "auto" (default) | "keyring" | "env"

[chat]
workspace = "my-team"
```

Named custom user keymaps live in `<config_dir>/kerm/keymaps/*.toml` (loaded by `KeymapRegistry` alongside pure built-in presets; 3-layer cascade: `base` preset → `[common.*]` → `[<svc>.*]`; see [`docs/keybindings.md`](keybindings.md), [ADR 0001](adr/0001-keymap-architecture-and-boundaries.md), and [ADR 0003](adr/0003-named-custom-keymaps.md)). Custom user themes live in `<config_dir>/kerm/themes/*.toml` (loaded by `ThemeRegistry` alongside built-in presets calibrated against `kerm-app::theme::contrast`'s 3-tier APCA contrast contract; see [`docs/services/chat/ux.md`](services/chat/ux.md#1-design-direction--themes)). Update check cadence timestamps and pending post-update "What's New" release notes are atomically stored in `<data_dir>/update-state.json`. Set `KERM_CONFIG_DIR`, `KERM_DATA_DIR`, or `KERM_CACHE_DIR` to override the resolved config, data, or cache directory (useful for isolated profiles and cross-platform testing); isolated paths created via `KermPaths::from_dir` (`KermPaths::use_os_keyring() == false`) disable the host OS keyring so tests never touch real OS credentials.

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
   - Terminal keyboard, mouse, paste, focus (`FocusIn`/`FocusOut`), theme change (DEC Mode 2031), and resize events (`kerm_tui::event::EventStream` backed by `termina`).
   - Completed HTTP responses, fenced by generation and request IDs (including per-key optimistic request fencing/rollback via `kerm-chat-core::sync::InFlightTracker`).
   - Live real-time events (when applicable, e.g. `kerm-chat-rt`).
   - Periodic tick (`150ms`) gated by `state.needs_tick()` (zero idle wakeups).
2. **Pure Reducer (`reduce(&mut state, action) -> Vec<Effect>`):**
   - Mutates `AppState` synchronously without blocking on I/O.
   - Returns declarative `Effect` values; fully unit-testable without a terminal or network.
3. **Effect Runner:** Spawns async tasks for each `Effect` and sends resulting `Action`s back into the `mpsc` channel.
4. **Renderer (`draw(frame, &state)`):** Pure projection into Ratatui widgets wrapped in DEC Mode 2026 synchronized output, using `kerm-tui`'s `TerminalSession` (which also progressively enables Kitty Keyboard Protocol `DISAMBIGUATE_ESCAPE_CODES`, DEC Mode 2027 Unicode Core grapheme-cluster width alignment, `DECAWM` autowrap suppression, `OSC 11` / `OSC 111` terminal background synchronization, and `OSC 9;4` native terminal progress bar teardown resets alongside `ProgressTracker`) and unified `FrameFixes` VT100 post-passes (buffer tail stripping paired with BCE line-tail `EL`, split-pane re-anchors, and modal interior `ECH` + right-border re-anchors). Message and thread streams keep a measured line cache (`MessageRenderCache.line_offsets`) and render only the viewport slice of logical lines, so deep scrolling in long history never re-wraps off-screen lines per frame.

---

## 4. Adding a New Service TUI (Checklist)

To add a new service `<svc>` (e.g. `drive`, `mail`, `cal`):

1. **Specify protocol & UX:** Add `docs/services/<svc>/api.md` (or `protocol.md`) and `docs/services/<svc>/ux.md`.
2. **Service crate:** Create `crates/services/kerm-<svc>-api/` depending on `kerm-core` (zero UI, zero i18n, full unit + wire-fixture + HTTP tests).
3. **App crate:** Create `crates/apps/kerm-<svc>/` (`lib.rs` + `app.rs` + thin `main.rs` + `locales/{en,fr}.toml`) depending on `kerm-core`, `kerm-tui`, and `kerm-<svc>-api`. Reuse `kerm-tui`'s shared modules rather than duplicating chrome:
   - **Layout & chrome:** app shell, dividers, spinners, banner toasts, and responsive help bars.
   - **Input & completion:** open composer, input box, input history, and fuzzy slash/inline (`@mention`, `:emoji:`) completion + ghost text.
   - **Modals & pickers:** modal frames/overlays, help modal, keymap/theme/notify/update/what's-new pickers, and registries (`KeymapRegistry`, `ThemeRegistry`).
   - **Terminal & text:** `TerminalSession`, event mapping, `FrameFixes`, and emoji/text/time/Markdown helpers.
4. **Register internal deps & release metadata:** Add `kerm-<svc>-api` to `[workspace.dependencies]` in root `Cargo.toml` (workspace members already glob `crates/{core,services,ui,apps}/*`), and register every new product crate in `release-plz.toml` (`[[package]]` with `version_group = "kerm"` plus `kerm-chat`'s `changelog_include`).
5. **Verify:** Pass `cargo fmt`, `cargo clippy`, `cargo doc` (`RUSTDOCFLAGS="-D warnings"`), `cargo xtask check`, `cargo nextest run` (+ `cargo test --doc`), and `cargo deny check`.

---

## 5. Adopted Crates (Build vs. Reuse)

| Responsibility | Crate | Notes |
| --- | --- | --- |
| TUI framework & backend | `ratatui` + `termina` (`ratatui-termina`) | Cross-platform (Windows, Linux, macOS), typed CSI/OSC & Mode 2031. |
| Keybinding dispatch & chords | `keybinds` | Multi-key chord matching and key-sequence parsing powering `kerm-tui::keymap`. |
| Clipboard text copy | `arboard` + OSC 52 | Environment-aware `kerm-tui::clipboard` routing: native OS clipboard (`arboard` w/ Wayland data-control) locally with OSC 52 fallback, or direct OSC 52 (`tmux` passthrough) over SSH. |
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
- **Mechanical Workspace Boundaries & Release Parity:** `xtask/` (`cargo xtask check`, `cargo xtask boundaries`, `cargo xtask release-plz`) validates the 4-layer directory layout, `kerm-<domain>-*` service naming, allowed internal dependency directions, `xtask` mutual isolation, transitive UI/i18n external bans, and `release-plz.toml` parity via offline `cargo metadata` on every `prek`, CI, and `cargo nextest run --workspace` run (see [ADR 0004](adr/0004-four-layer-workspace-and-mechanical-boundaries.md)).
- **Overflow Safety:** `overflow-checks = true` enabled in both `dev` and `release` profiles.
