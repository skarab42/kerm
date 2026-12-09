# Open Audit Issues — Silent Errors & Implicit Panics

Living backlog generated from a 2-pass repository audit (4 domain specialists + independent adversarial Challenger) covering production code across `crates/core/*`, `crates/services/*`, and `crates/apps/*`.

Remove each entry as soon as its fix and closure check land; delete this file once empty.

---

## P2 — Silent Runtime, Media & Protocol Errors

### 6. Meet media transport, TURN, Colibri WS, Opus codec, and `cpal`/mutex errors swallowed (`kerm-meet-media`)
- **Sites:**
  - `crates/services/kerm-meet-media/src/turn.rs:129-142, 196-201` (`create_permission`, `send_to`, `poll` ignoring `TurnPollRet::Closed`)
  - `crates/services/kerm-meet-media/src/session.rs:194, 259` (UDP recv/send `io::Error`)
  - `crates/services/kerm-meet-media/src/colibri_ws.rs:44, 132, 137, 140` (WS `Err(_)` silent exit, Pong send, `try_send` constraints/events)
  - `crates/services/kerm-meet-media/src/webrtc/rtp.rs:35-37, 142-144` (Opus encode, `new_mono`, decode)
  - `crates/services/kerm-meet-media/src/audio.rs:34-41, 118, 129, 171, 236, 331` (`cpal` device enumeration, `Mutex` poison)
- **Mechanism:** Errors across TURN allocation/send, UDP I/O, Colibri WebSocket, Opus encoding/decoding, and audio device/queue locks are discarded without logging or propagation.
- **Consequence:** Dropped calls, one-way/missing audio, stalled video constraints, or empty device lists leave zero trace in logs.
- **Closure check:** Propagate or `tracing::warn!`/`debug!`-log every error path; handle `TurnPollRet::Closed` by clearing `ctx.turn_relay = None`; log and recover or fail explicitly on mutex poisoning.

### 7. Protocol XML & JSON decoders silently discard parse errors (`kerm-meet-rt`, `kerm-meet-media`, `kerm-chat-rt`, `kerm-chat-api`)
- **Sites:**
  - `crates/services/kerm-meet-rt/src/xml/parse.rs:133, 184, 236, 261, 304`
  - `crates/services/kerm-meet-rt/src/xml/parse/iq.rs:71, 115`
  - `crates/services/kerm-meet-rt/src/xml/parse/jingle.rs:52`
  - `crates/services/kerm-meet-rt/src/xml/parse/jingle/json_sources.rs:10`
  - `crates/services/kerm-meet-media/src/colibri.rs:130, 136`
  - `crates/services/kerm-chat-rt/src/session/pump.rs:229-240` (`TypingPayload::from_frame`)
  - `crates/services/kerm-chat-api/src/models/user.rs:56-63` (`CurrentUser::custom_status`)
- **Mechanism:** `quick_xml` `Err(_)` arms and `serde_json` `.ok()` / `unwrap_or_default()` discard malformed payloads without logging; `CustomStatus` lacks `null_or_default` so PHP/Laravel `null` fields silently erase custom status.
- **Consequence:** Upstream wire-format drift or malformed frames silently drop media sources, speaker updates, typing indicators, or custom statuses.
- **Closure check:** Split `Err(err)` arms to log `tracing::debug!`/`warn!`; add `deserialize_with = "null_or_default"` to `CustomStatus` and surface/log parse failures with unit tests.

### 8. Chat app background tasks, GIF decode, startup client init, and Pusher warnings swallowed (`kerm-chat`)
- **Sites:**
  - `crates/apps/kerm-chat/src/loader.rs:105-108` (`list_custom_emojis(...).unwrap_or_default()`)
  - `crates/apps/kerm-chat/src/runtime/context.rs:62, 75, 88, 118` (`build_http_client(...).ok()`, `RefreshCoalescer` mutex poison)
  - `crates/apps/kerm-chat/src/runtime/media_tasks.rs:105` & `transfer_tasks.rs:53, 92, 112` (`spawn_blocking` `JoinError`)
  - `crates/apps/kerm-chat/src/attachments/decoder.rs:96` (`decode_gif` treats `Err` as EOF)
  - `crates/apps/kerm-chat/src/runtime.rs:304-314` (`build_initial_state` discards error and reports `ChatClient::new` failure as `error.invalid_token`)
  - `crates/apps/kerm-chat/src/action/realtime.rs:38` (`RealtimeEvent::Warning(_)` ignored — Pusher `"pusher:error"` is never logged anywhere)
  - `crates/apps/kerm-chat/src/attachments/clipboard.rs:106, 143, 147, 151` (`let _ = remove_file` ignores non-`NotFound` cleanup errors)
- **Mechanism:** Real failures across loaders, blocking tasks, GIF decoding, startup init, Pusher warnings, and temp cleanup are dropped without logging.
- **Consequence:** Silent degradation (missing emojis, broken external previews, truncated GIFs, unlogged panics in `spawn_blocking`, unlogged Pusher server errors, leaked temp PNGs).
- **Closure check:** Log `tracing::warn!` (or `debug!` for temp cleanup) on every error path; distinguish token parse vs `ChatClient::new` failure in `build_initial_state`.

---

## P3 — TUI Bootstrap & Terminal Write Logging

### 9. TUI event stream `io::Error` and invalid `--log-level` silently dropped (`kerm-tui`)
- **Sites:** `crates/core/kerm-tui/src/terminal.rs:178`, `crates/core/kerm-tui/src/logging.rs:34`
- **Mechanism:** `map_terminal_event` maps `Some(Err(_))` to `TerminalEvent::Quit` without logging; `logging::init` falls back from invalid `EnvFilter` to `"info"` without warning.
- **Consequence:** Terminal read crashes look like clean exits; typos in `--log-level` go unnoticed.
- **Closure check:** Split `Some(Err(err))` in `map_terminal_event` to `tracing::error!`; retain invalid filter error in `logging::init` and emit `tracing::warn!` right after `.init()`.

### 10. Terminal synchronized-update, `clear()`, and HD graphics writes silently discard `io::Error` (`kerm-chat`, `kerm-meet`)
- **Sites:**
  - `crates/apps/kerm-chat/src/runtime.rs:144, 146, 161`, `runtime/hd_preview.rs:128-129, 166, 168-170`
  - `crates/apps/kerm-meet/src/runtime.rs:293, 295, 314`, `runtime/hd_video.rs:146-147, 185, 187-189`
- **Mechanism:** `let _ = execute!(...)`, `let _ = terminal.clear()`, and `let _ = out.write_all(...)` / `out.flush()` discard terminal I/O errors.
- **Consequence:** Corrupted terminal frames or Kitty/Sixel graphics leave no error record in logs.
- **Closure check:** Replace `let _ =` with `if let Err(err) = ... { tracing::warn!(...); }` (or shared helper in `kerm-tui`).

---

## Follow-up Guardrails (Post-Cleanup)

Once items 1–10 are resolved:
1. Enable `let_underscore_must_use = "deny"` in `Cargo.toml` (`[workspace.lints.clippy]`) so `let _ = <Result>` can never pass CI again without an explicit `#[expect(clippy::let_underscore_must_use, reason = "...")]`.
2. Document the explicit **No Silent Errors** invariant in `AGENTS.md` (every `Result::Err` in production must be propagated or logged via `tracing`).
