# kirck Architecture

## 1. Workspace Layout

`kirck` is structured as a 3-crate Cargo workspace to enforce SRP, keep domain logic testable without a terminal, and minimize incremental rebuild times:

```text
kirck/
├── .cargo/config.toml        # global-min-publish-age = "7 days", cargo aliases
├── .github/workflows/ci.yml  # Windows, macOS, and Linux verification matrix
├── Cargo.toml                # workspace manifest, strict lints, shared dependencies
├── clippy.toml               # complexity & function-length thresholds
├── deny.toml                 # cargo-deny license, advisory & duplicate checks
├── rust-toolchain.toml       # pinned nightly toolchain (rustfmt + clippy)
├── rustfmt.toml              # formatting rules
└── crates/
    ├── kchat-api/            # Pure HTTP client, domain types, PHP quirk deserializers
    ├── kchat-realtime/       # Pusher v7 WebSocket client & event decoder
    └── kirck/                # Terminal UI binary (TEA loop, widgets, slash commands)
```

### Dependency Direction

```text
kirck (binary)
 ├── kchat-api        (no UI, no WebSocket)
 └── kchat-realtime   (no UI; depends on kchat-api for broadcasting auth)
```

- `kchat-api` has zero awareness of Ratatui, terminals, or WebSockets.
- `kchat-realtime` owns WebSocket transport, Pusher v7 framing, heartbeats, and reconnects, delegating `POST /broadcasting/auth` to `kchat-api`.
- `kirck` owns terminal setup/teardown, TEA state management, rendering, and user input.

---

## 2. Runtime & Concurrency Model (`kirck`)

The TUI follows **The Elm Architecture (TEA)** over `tokio`:

1. **Event Loop (single UI task):** Receives `Action` values from a bounded `tokio::sync::mpsc` channel:
   - Terminal keyboard, mouse, paste, and resize events (`crossterm::event::EventStream`).
   - Completed HTTP responses (`kchat-api` tasks), fenced by `workspace_generation` and request IDs.
   - Live real-time events (`kchat-realtime` stream).
   - Periodic tick (`150ms`) gated by `state.needs_tick()`—active only while typing indicators or loading spinners are running (zero idle wakeups).
2. **Pure Reducer (`reduce(&mut state, action) -> Vec<Effect>`):**
   - Mutates `AppState` synchronously without blocking on I/O.
   - Returns declarative `Effect` values (e.g., `LoadChannelPosts`, `SendMessage`, `MarkChannelViewed`, `UpdateStatus`, `SaveTheme`).
   - Fully unit-testable without a terminal or network.
3. **Effect Runner:** Spawns async tasks for each `Effect` (coalescing rapid post/channel/status refreshes) and sends resulting `Action`s back into the `mpsc` channel.
4. **Renderer (`draw(frame, &state)`):** Pure projection of `AppState` into Ratatui widgets wrapped in DEC Mode 2026 synchronized output (`BeginSynchronizedUpdate`/`EndSynchronizedUpdate`), recording `LayoutRegions` for mouse hit-testing and emitting VT100 `EL` (`CSI K`) past each chat row's last visible cell to prevent `ConPTY`/`xterm.js` trailing-character artifacts without flicker.

---

## 3. Adopted Crates (Build vs. Reuse)

`kirck` prefers mature, actively maintained ecosystem crates over custom code:

| Responsibility | Crate | Notes |
| --- | --- | --- |
| TUI framework & backend | `ratatui` + `crossterm` | Cross-platform (Windows, Linux, macOS). |
| Markdown rendering | `tui-markdown` | Maintained by Ratatui core (`joshka`); converts Markdown directly to `ratatui::text::Text`. |
| Multi-line composer | `ratatui-textarea` | Cursor, editing shortcuts, undo/redo, multi-line input. |
| Scrollable views | `ratatui` `Paragraph` | Wrapped visual line counting (`unstable-rendered-line-info`) and bottom-anchored scrollback. |
| Emoji `:shortcode:` lookup | `emojis` | Complete Unicode table + shortcode resolution. |
| Async runtime | `tokio` | `mpsc` channels, timers, async I/O. |
| HTTP client | `reqwest` (`rustls`) | Zero OpenSSL dependency on Windows. |
| WebSocket client | `tokio-tungstenite` (`rustls`) | Backing transport for `kchat-realtime` Pusher v7 glue. |
| Serialization | `serde` + `serde_json` | Paired with small custom deserializers for Infomaniak PHP quirks. |
| Dates & timestamps | `time` | Formatting `HH:MM` and date separators without `chrono` pitfalls. |
| CLI parsing | `clap` (`derive`) | CLI flags and help output (`IK_API_TOKEN` is resolved via `config.rs` + `dotenvy`). |
| Internationalization | `rust-i18n` + `sys-locale` | Compile-time TOML translations (`en`, `fr`) embedded in `kirck` only; libraries stay locale-agnostic. |
| Error handling | `thiserror` (libs) / `color-eyre` (bin) | Typed library errors, clean panic/error reports in CLI. |
| Logging | `tracing` + `tracing-appender` | Writes structured logs to file (never stdout/stderr in TUI). |

---

## 4. Supply-Chain & Quality Guardrails

- **7-Day Dependency Cooldown:** Enforced via `.cargo/config.toml`:
  ```toml
  [registry]
  global-min-publish-age = "7 days"
  ```
- **Static Analysis & Auditing:**
  - `cargo clippy` with `all`, `pedantic`, `nursery`, `cargo`, `unwrap_used`, `expect_used`, `panic`, `allow_attributes`, `cognitive_complexity` (`<= 10`), and `too_many_lines` (`<= 50`) set to `deny`.
  - `cargo-deny` enforcing license allowlist (`MIT`, `Apache-2.0`, `Unicode-3.0`, `Zlib`, plus any audited BSD/ISC if required by `rustls`/`ring`), `wildcards = "deny"`, `unknown-registry = "deny"`, and `multiple-versions = "deny"`.
- **Overflow Safety:** `overflow-checks = true` enabled in both `dev` and `release` profiles.
