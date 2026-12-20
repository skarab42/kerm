# kerm Suite Roadmap

High-level status and direction across the `kerm` suite.

> **Single source of truth for the backlog:** All planned features, bugs, and quick wins are tracked in **[GitHub Issues](https://github.com/skarab42/kerm/issues)** using orthogonal labels (`area:*`, `priority:*`, `status:*`, `good first issue`). This document intentionally stays high-level so it never drifts from the issue tracker.

---

## Suite Status (Shipped)

| Scope | Code | Status & Highlights | Live Backlog |
| --- | :---: | --- | --- |
| **`kerm-chat`** | `KRM-01` | **M4 — Post-MVP & Polish:** Real-time Pusher v7 + reconnect resync, bidirectional pagination (`before`/`after`/`around`), Markdown + custom emojis, webhook/bot cards & `BOT` badges, internal permalink previews + in-app jump-to-post (`g`), dedicated Threads view (`All`/`Unread`, `Ctrl+T`), dedicated Drafts & Scheduled panel (`Alt+d`) + scheduled messages (`Alt+s` / `/schedule`), message reminders (`m` / `/reminders`), reactions, file uploads & in-TUI media preview (`v`, Halfblocks + Kitty/Sixel + GIF), `Ctrl+K` Quick Switcher, `/meet` authenticated kMeet bridge (suspend/resume handoff + browser fallback), `/ws`/`/theme`/`/status`, onboarding. | [`area:chat`](https://github.com/skarab42/kerm/issues?q=is%3Aissue+is%3Aopen+label%3Aarea%3Achat) |
| **`kerm-meet`** | `KRM-02` | **Lots 0–5 Complete:** Pure-Rust XMPP/MUC/Jicofo/Jingle signaling, `str0m` Sans-IO WebRTC voice (`opus1` + `cpal` + TURN/TLS + `/audio`), Colibri SCTP + VP8 video receive (`kerm-tui::graphics` Halfblocks + Kitty/Sixel + speaker pinning), `nokhwa` webcam send (`vp8-encoder` + `/camera` + local preview), authenticated `KERM_MEET_JWT` handoff (`--subject`/`--from-chat`), 10-digit meeting codes, and `/2/profile` auto-nick. | [`area:meet`](https://github.com/skarab42/kerm/issues?q=is%3Aissue+is%3Aopen+label%3Aarea%3Ameet) |
| **`kerm-core`, `kerm-app`, `kerm-tui` & `kerm-chat-core`** | — | **Shared Platform:** 4-layer Rust Edition 2024 workspace, redacted `BearerToken`, hierarchical `SecretStore` (native OS keyring + `.env` fallback), sectioned `config.toml`, SHA-256-verified self-updater (`/update` & `--update` + What's New modal), UI-agnostic `kerm-app` utilities & headless `kerm-chat-core` foundation, 4 built-in + custom `.toml` themes + `NO_COLOR`, configurable keymaps (`default`/`vim`/`vscode` presets + custom `keymaps/*.toml` with `/keymap new|edit|update|reload`), `TerminalSession`, grapheme-safe `wrap_styled_spans`, shared composer/modal/list/graphics primitives, `en`/`fr` i18n parity. | [`area:platform`](https://github.com/skarab42/kerm/issues?q=is%3Aissue+is%3Aopen+label%3Aarea%3Aplatform) |
| **Packaging & CI** | — | Nix flake (Linux + macOS), GitHub Actions matrix (Linux, Windows, macOS), `prek` + `cargo-dry4rust`/`jscpd` DRY gates, `release-plz` (`git_only`) + `cargo-dist` automated `v0.1.x` releases & installers. | [`area:infra`](https://github.com/skarab42/kerm/issues?q=is%3Aissue+is%3Aopen+label%3Aarea%3Ainfra) |

---

## Browsing the Backlog (For Contributors & AI Agents)

- **Next up / high-value quick wins:** [`priority:p1` + `status:ready`](https://github.com/skarab42/kerm/issues?q=is%3Aissue+is%3Aopen+label%3Apriority%3Ap1+label%3Astatus%3Aready)
- **Great starting points:** [`good first issue`](https://github.com/skarab42/kerm/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22)
- **Currently in progress:** [`status:in-progress`](https://github.com/skarab42/kerm/issues?q=is%3Aissue+is%3Aopen+label%3Astatus%3Ain-progress)
- **External triage queue:** [`status:triage`](https://github.com/skarab42/kerm/issues?q=is%3Aissue+is%3Aopen+label%3Astatus%3Atriage)
