# Open Audit Issues — Silent Errors & Implicit Panics

Living backlog generated from a 2-pass repository audit (4 domain specialists + independent adversarial Challenger) covering production code across `crates/core/*`, `crates/services/*`, and `crates/apps/*`.

Remove each entry as soon as its fix and closure check land; delete this file once empty.

---

## P2 — Silent Chat App Task Errors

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
