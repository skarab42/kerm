# kirck

**k**Chat + **IRC** — a terminal user interface (TUI) for [Infomaniak kChat](https://www.infomaniak.com/en/ksuite/kchat), written in Rust.

`kirck` pairs a frameless Charm-inspired TUI (workspace/channel sidebar, unread badges, author-grouped Markdown stream, real-time Pusher updates) with keyboard-first IRC workflows (`/commands`, fast channel switching, and terminal-native themes).

> **Status:** M3.2 complete (live chat sending, Pusher real-time, and read receipts working; M3.3 slash commands & quick switcher next). See [Roadmap](docs/roadmap.md) for current progress.

## Documentation

Each document has a single responsibility:

| Document | Purpose |
| --- | --- |
| [docs/roadmap.md](docs/roadmap.md) | Current project status and ordered milestones (what is left to build) |
| [docs/architecture.md](docs/architecture.md) | Cargo workspace layout, crate boundaries, concurrency model, and adopted crates |
| [docs/kchat-api.md](docs/kchat-api.md) | Standalone Infomaniak kChat HTTP API & Pusher v7 real-time protocol specification |
| [docs/ux-v0.1.md](docs/ux-v0.1.md) | v0.1 TUI layout, keybindings, slash commands, and token configuration |
| [AGENTS.md](AGENTS.md) | Engineering standards, lint guardrails, and verification workflow |

## Quick Start *(once M3 is complete)*

```powershell
$env:IK_API_TOKEN = "<your-infomaniak-api-token>"
cargo run -p kirck
```

## License

Dual-licensed under MIT OR Apache-2.0.
