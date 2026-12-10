# `kerm-meet` Roadmap (`KRM-02`)

Current state and prioritized remaining work for `kerm-meet`. Shared platform milestones (keybindings TOML, notifications, custom themes, OS keychain) are tracked in [`docs/roadmap.md`](../../roadmap.md).

---

## Shipped Today (Lots 0–4)

- **Lot 0 & Lot 1 — Signaling & Room TUI:** Verified XMPP/MUC/Jicofo/Jingle signaling spec ([`protocol.md`](protocol.md)), pure-Rust `kerm-meet-rt` client (RFC 7395 WebSocket, SASL `ANONYMOUS`, XEP-0215 `extdisco`, Jicofo allocation, MUC presence/chat, `disco#info`, full Jingle `session-initiate`/`session-accept`/`source-add`/`source-remove`), and `kerm-meet` TUI (lobby, recent rooms, live participants, mute/cam/hand controls, room chat).
- **Lot 2 — Live Voice:** Pure-Rust `kerm-meet-media` engine (`str0m` Sans-IO ICE/DTLS-SRTP with `rust-crypto`, RFC 8656 `turns` TCP:443 relay via `turn-client-rustls`, `opus1` 48 kHz mono VoIP codec, `cpal` cross-platform audio I/O with graceful listen-only/headless degradation), mic mute sync, live 4-step Unicode VU meters, and `/audio` (`a`) device picker persisted in `[meet]` of `config.toml`.
- **Lot 3 — Live Video Receive:** Shared `kerm-tui::graphics` (Halfblocks + Kitty/Sixel), Colibri SCTP bridge channel (`ReceiverVideoConstraints` 180p/360p/off + `DominantSpeakerEndpointChangeEvent`), pure-Rust RFC 7741 VP8 RTP depacketizer + `vp8-decoder` (rate-limited RTCP PLI, BT.601 I400/I420→RGBA8, <= 20 FPS non-blocking delivery), in-TUI video stage with speaker pinning (`n`/`p`/click), `/video` (`w`) toggle, and off-thread HD Kitty/Sixel rendering.
- **Lot 4 — Webcam Send:** Cross-platform `nokhwa` capture (MSMF/V4L2/AVFoundation, pure-Rust MJPEG/YUYV/NV12/RGB decoding, SIMD Hamming downscaling via `fast_image_resize` to bounded 960×540 even dimensions, graceful headless fallback), off-thread pure-Rust `vp8-encoder` (1.2 Mbps target at 20 fps) + RFC 7741 packetizer + RTCP PLI keyframe handling, live `v`/`/cam [on|off]` toggle synced with MUC `<videomuted>`, local webcam preview in the Video Stage, and `/camera` (`c`) device picker persisted in `[meet]` of `config.toml`.

---

## Remaining Work (Prioritized)

1. **Lot 5 — Calendar & `kerm-chat` Bridge *(Next)*:**
   - `kerm-meet-api` client for scheduled kMeet meetings (list upcoming rooms, join directly from lobby).
   - `/meet` command bridge inside `kerm-chat` to start or join a room from a channel or DM.
2. **Audio & Video Polish:**
   - Acoustic echo cancellation / noise suppression options and push-to-talk keybinding (wired through `kerm-tui` configurable keybindings).
   - Multi-tile video stage layout (e.g. 2×2 grid on wide terminals) alongside pinned speaker view.
3. **Screen Share Receive / Send *(Exploratory)*:**
   - Receive and preview remote screen-share video tracks cleanly in the HD Video Stage.
