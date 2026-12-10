# kerm Roadmap

## Current Status

- **Suite Architecture:** **3-Layer Multi-TUI Platform (`kerm`)** with two live apps (`kerm-chat` and `kerm-meet` Lot 4 Webcam Send).
- **Packaging:** Nix flake at the repository root (`kerm-chat` / `kerm-meet` packages & apps, dev shell, and the four quality gates exposed as flake checks; Linux + aarch64-darwin).
- **`kerm-chat` Phase:** **M4 — Post-MVP & Polish** (in progress).
- **Completed Foundations (M0–M3):**
  - **M0:** Rust Edition 2024 workspace, 7-day supply-chain cooldown, strict Clippy/deny gates, `en`/`fr` i18n with key-parity tests.
  - **M1 (`kerm-chat-api`):** Two-tier routing, redacted `BearerToken`, PHP/Laravel quirk deserializers, v0.1 + status + threads + files endpoints, wire fixture & HTTP tests.
  - **M2 (`kerm-chat-rt`):** Pusher v7 WebSocket client, `/broadcasting/auth`, heartbeats, exponential backoff, loopback tests.
  - **M3 (`kerm-chat` v0.1 MVP):** Open-layout TUI, onboarding + config persistence, multi-line composer, live Pusher sync + reconnect resync, read receipts, typing indicators, slash commands, `Ctrl+K` Quick Switcher, upward pagination (500-post buffer), and cross-platform mouse support.

---

## Completed in M4 & Suite Platform

- **Multi-TUI Workspace (`kerm`):** Trademark-free `kerm-*` naming across all crates, 3-layer workspace (`core` / `services` / `apps`), shared `kerm-core` (`BearerToken`, hierarchical `SecretStore` with `KERM_<SVC>_API_TOKEN` → `KERM_API_TOKEN`, sectioned `config.toml`, HTTP helpers) and `kerm-tui` (`Theme`, `TerminalSession`, VT100 render post-passes, `logging`, `i18n` helpers).
- **Themes & Accessibility:** Interactive `/theme` modal picker with live preview and `Esc` revert, `light` daylight preset, and `NO_COLOR` monochrome mode (`REVERSED` selection).
- **Presence & Status:** `/status` command & interactive modal picker (`online`, `away`, `dnd`, `offline`), custom status with emoji + text, and own presence dot/custom status preview in the status strip.
- **Cross-Platform Hardening, CI & Releases:** `Press | Repeat` key filtering, `Ctrl+J` universal newline fallback, `0o700`/`0o600` Unix permissions, GitHub Actions CI matrix (Windows, macOS, Linux with `rustfmt`, `clippy`, `rustdoc`, `RUST_LOG`-backed test tracing, and weekly `cargo-deny`), and multi-OS binary release workflow (`canary` rolling prerelease + `v*` tags).
- **TUI Ergonomics & Layout Stability:** `60×16` minimum-size guard, fixed 1-line transient slot + anchored overlays, sidebar section spacers & right-aligned badges, priority-aware status strip, responsive help bar (`[/?]`), header topic truncation & scroll-position badge, Unicode-width dividers, and Braille loading spinner.
- **Composer UX — Command Registry, Autocomplete & History:** Single-source-of-truth `COMMAND_SPECS` registry, fuzzy subsequence autocomplete + dim inline ghost-text, prefix-filtered `↑`/`↓` history persisted per service, and interactive `/ws` modal picker.
- **Message Actions & Threads (Full CRT Support):** Selection, edit (`e`/`Ctrl+E`), delete confirmation (`d`), filterable emoji reaction picker (`r`), adaptive Thread panel (`>= 110` cols split / `< 110` cols dedicated), upward pagination, `UNREAD THREADS` sidebar section, and collapsible sidebar sections.
- **Rich Media (`kerm-chat`):** Attachment upload (drag & drop, `/attach`, clipboard paste), open/save attachments & links, OpenGraph embed cards, and in-TUI media preview (Halfblocks + Kitty/Sixel HD graphics + GIF animation).

---

## Next Milestones (Prioritized)

### 1. Live Conferencing TUI — `kerm-meet` *(In Progress)*
- **Completed — Lot 0 & Lot 1 (Signaling & Room TUI):** Verified XMPP/MUC/Jicofo/Jingle signaling spec (`docs/services/meet/protocol.md`), pure-Rust `kerm-meet-rt` client (RFC 7395 WebSocket, SASL `ANONYMOUS`, XEP-0215 `extdisco`, Jicofo allocation, MUC presence/chat, `disco#info`, full Jingle `session-initiate`/`session-accept`/`source-add`/`source-remove`), and `kerm-meet` TUI (lobby, recent rooms, live participants, mute/cam/hand controls, room chat).
- **Completed — Lot 2 (Live Voice):** Pure-Rust `kerm-meet-media` engine (`str0m` Sans-IO ICE/DTLS-SRTP with `rust-crypto`, RFC 8656 `turns` TCP:443 relay via `turn-client-rustls`, `opus1` 48 kHz mono VoIP codec, `cpal` cross-platform audio I/O with graceful listen-only/headless degradation), real mic mute synchronization, live 4-step Unicode VU meters, and `/audio` (`a`) device picker modal persisted in `[meet]` of `config.toml`.
- **Completed — Lot 3 (Live Video Receive):** Shared `kerm-tui::graphics` (`RgbaFrame`, `GraphicsProtocol`, Halfblocks + Kitty/Sixel), Colibri SCTP bridge channel (`ReceiverVideoConstraints` 180p/360p/off + `DominantSpeakerEndpointChangeEvent`), pure-Rust RFC 7741 VP8 RTP depacketizer + `vp8-decoder` (with rate-limited RTCP PLI, BT.601 I420→RGBA8, <= 20 FPS non-blocking delivery), in-TUI video stage with speaker pinning (`n`/`p`/click), `/video` (`w`) toggle, and off-thread HD Kitty/Sixel rendering.
- **Completed — Lot 4 (Webcam Send):** Cross-platform `nokhwa` capture (MSMF/V4L2/AVFoundation, pure-Rust MJPEG/YUYV/NV12/RGB decoding via `zune-jpeg`, SIMD Hamming downscaling via `fast_image_resize` to bounded 960×540 even dimensions, graceful headless fallback), off-thread pure-Rust `vp8-encoder` (1.2 Mbps target at 20 fps) + RFC 7741 packetizer + RTCP PLI keyframe handling in `VoicePeer`, live `v`/`/cam [on|off]` toggle synced with MUC `<videomuted>`, local webcam preview in the Video Stage (Halfblocks + Kitty/Sixel HD), and `/camera` (`c`) device picker persisted in `[meet]` of `config.toml`.
- **Next — Lot 5 (Calendar & Bridge):** `kerm-meet-api` for scheduled meetings + `/meet` bridge in `kerm-chat`.

### 2. Suite-Wide & `kerm-chat` M4 Remaining
1. **OS Keychain Backend (`kerm-core`):** Implement `keyring` backend behind `[auth] backend = "auto" | "keyring" | "env"` for all `kerm` apps.
2. **Custom User Themes (`kerm-tui`):** Load user-defined `.toml` theme files from `<config_dir>/kerm/themes/` for all `kerm` apps.
3. **Global Search & Saved Posts (`kerm-chat`):** Workspace message search (`POST /api/v4/teams/:teamId/posts/search`) with jump-to-channel, plus flagged/saved posts.
4. **New DM & User Search (`kerm-chat`):** User-search and direct-channel creation endpoints so `/msg <user>` can open new DMs.
