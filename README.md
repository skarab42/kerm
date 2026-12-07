# kerm

A modular, Charm-inspired suite of terminal user interfaces (TUIs) written in Rust.

> **Disclaimer:** `kerm` is an independent, unofficial third-party open-source project. It is not affiliated with, endorsed by, or sponsored by Infomaniak. All product names and trademarks belong to their respective owners and are referenced solely to describe protocol compatibility.

`kerm` currently ships **`kerm-chat`** — a frameless team-chat TUI (workspace/channel sidebar, unread badges, author-grouped Markdown stream, real-time Pusher sync, threads, rich media, and keyboard-first `/commands`) — built on a shared multi-TUI platform (`kerm-core` + `kerm-tui`) ready for additional services such as **`kerm-meet`**, `kerm-drive`, and `kerm-mail`.

> **Status:** **Multi-TUI Foundation (`kerm`) Complete** + **`kerm-chat` M4 — Post-MVP & Polish**. See [Roadmap](docs/roadmap.md) for current progress and upcoming milestones.

## Documentation

Each document has a single responsibility:

| Document | Purpose |
| --- | --- |
| [docs/roadmap.md](docs/roadmap.md) | Current project status and ordered milestones across the suite |
| [docs/architecture.md](docs/architecture.md) | 3-layer Cargo workspace (`core` / `services` / `apps`), TEA model, and guide to adding new TUIs |
| [docs/services/chat/api.md](docs/services/chat/api.md) | Standalone team-chat HTTP API & Pusher v7 real-time protocol specification |
| [docs/services/chat/ux.md](docs/services/chat/ux.md) | `kerm-chat` TUI layout, themes, keybindings, mouse interactions, slash commands, and configuration |
| [AGENTS.md](AGENTS.md) | Engineering standards, lint guardrails, and verification workflow |

## Quick Start

```powershell
$env:KERM_API_TOKEN = "<your-api-token>"
cargo run -p kerm-chat
```

## License

Dual-licensed under MIT OR Apache-2.0.
