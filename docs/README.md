# kerm Documentation Portal

Single-responsibility documentation for the `kerm` terminal suite. Each topic lives in one canonical place.

## Users & Quick Start

| Document | Audience & Scope |
| --- | --- |
| [README.md](../README.md) | Overview, prebuilt installers, Nix, and quick-start commands |
| [Roadmap](roadmap.md) | Suite status, active parity waves (`P1`/`P2`/`P3`), and GitHub Issues backlog filters |
| [Keybindings](keybindings.md) | Built-in presets (`default`, `vim`, `vscode`), custom `keymaps/*.toml`, and action reference |
| [`kerm-chat` UX Specification](services/chat/ux.md) | Layout, themes, slash commands, mouse interactions, onboarding, and `[chat]` configuration |

## Architecture & ADRs

| Document | Audience & Scope |
| --- | --- |
| [Architecture](architecture.md) | 4-layer workspace (`core` / `services` / `ui` / `apps`), shared config, TEA model, and adding TUIs |
| [Architecture Decision Records](adr/README.md) | Immutable design decisions (keymaps, headless chat core, 4-layer mechanical boundaries) |
| [Headless Chat Core](services/chat/headless-core.md) | Module ownership map across `kerm-app`, `kerm-chat-core`, `kerm-tui`, and `kerm-chat` |
| [Brand System](brand.md) | 7×7 dot-matrix glyphs, SVG assets, module codes (`KRM-01`..`KRM-09`), and TUI conventions |

## Service Specifications

### `kerm-chat` (`KRM-01`)

| Document | Scope |
| --- | --- |
| [API & Real-Time Protocol](services/chat/api.md) | Standalone kChat REST API, PHP/Laravel wire quirks, and Pusher v7 WebSocket contract |
| [kChat Feature Parity Matrix](services/chat/kchat-parity.md) | Complete official kChat feature catalog paired with `kerm-chat` parity status and wave targets |
| [UX Specification](services/chat/ux.md) | Screen layout, themes, views, slash commands, mouse support, and notifications |
| [Headless Core](services/chat/headless-core.md) | `kerm-chat-core` vs `kerm-chat` TUI module boundaries |

### `kerm-meet` (`KRM-02`)

| Document | Scope |
| --- | --- |
| [Meet Signaling Protocol](services/meet/protocol.md) | XMPP-over-WebSocket (RFC 7395), MUC, Jicofo, and Jingle signaling specification |

## Contributing & Engineering Standards

| Document | Scope |
| --- | --- |
| [CONTRIBUTING.md](../CONTRIBUTING.md) | Contributor workflow, dev environment, commit conventions, and `prek` hook setup |
| [AGENTS.md](../AGENTS.md) | Engineering standards, Rust lint guardrails, and mandatory verification gates |
| [studio/README.md](../studio/README.md) | Visual docs & showcase media pipeline (VHS tapes, mock servers, Remotion) |
