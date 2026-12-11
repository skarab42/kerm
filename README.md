<p align="left">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/kerm-hero-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="assets/brand/kerm-hero-light.svg">
    <img alt="kerm — A modular suite of terminal apps for kSuite" src="assets/brand/kerm-hero-dark.svg" width="460">
  </picture>
</p>

> **Disclaimer:** `kerm` is an independent, unofficial third-party open-source project. It is not affiliated with, endorsed by, or sponsored by Infomaniak. All product names and trademarks belong to their respective owners and are referenced solely to describe protocol compatibility.
>
> **Full disclosure:** This project is **100% vibe-coded** with AI coding agents — supervised (and lovingly tortured) by a human with a mildly unhealthy obsession for clean code, refactors, zero-panic Rust, strict Clippy thresholds, and `cargo-deny`.

https://github.com/user-attachments/assets/6cfefd65-c0bd-4293-8ee3-ba39f7c1c4d5

## The Suite

### Shipping Today

| | Module | Code | What it does |
| :---: | --- | :---: | --- |
| <picture><source media="(prefers-color-scheme: dark)" srcset="assets/brand/icons/chat-dark.svg"><source media="(prefers-color-scheme: light)" srcset="assets/brand/icons/chat-light.svg"><img alt="kerm-chat" src="assets/brand/icons/chat-dark.svg" width="38"></picture> | **`kerm-chat`** | `KRM-01` | Team-chat TUI — workspace/channel sidebar, unread badges, author-grouped Markdown stream, real-time Pusher sync, threads, rich media, and keyboard-first `/commands`. |
| <picture><source media="(prefers-color-scheme: dark)" srcset="assets/brand/icons/meet-dark.svg"><source media="(prefers-color-scheme: light)" srcset="assets/brand/icons/meet-light.svg"><img alt="kerm-meet" src="assets/brand/icons/meet-dark.svg" width="38"></picture> | **`kerm-meet`** | `KRM-02` | Live conferencing TUI — RFC 7395 XMPP/MUC/Jingle (`kerm-meet-rt`), pure-Rust Opus/VP8/WebRTC/TURN voice & bidirectional video (`kerm-meet-media`), `/audio` & `/camera` device pickers, live VU meters, Halfblocks + Kitty/Sixel video stage with local preview, and room chat. |

### Maybe Coming Soon™ *(powered by AI agents & relentless human refactoring)*

<table>
  <tr>
    <td align="center" width="120">
      <picture><source media="(prefers-color-scheme: dark)" srcset="assets/brand/icons/mail-dark.svg"><source media="(prefers-color-scheme: light)" srcset="assets/brand/icons/mail-light.svg"><img alt="kerm-mail" src="assets/brand/icons/mail-dark.svg" width="44"></picture><br>
      <sub><strong>kerm-mail</strong><br><code>KRM-03</code></sub>
    </td>
    <td align="center" width="120">
      <picture><source media="(prefers-color-scheme: dark)" srcset="assets/brand/icons/drive-dark.svg"><source media="(prefers-color-scheme: light)" srcset="assets/brand/icons/drive-light.svg"><img alt="kerm-drive" src="assets/brand/icons/drive-dark.svg" width="44"></picture><br>
      <sub><strong>kerm-drive</strong><br><code>KRM-04</code></sub>
    </td>
    <td align="center" width="120">
      <picture><source media="(prefers-color-scheme: dark)" srcset="assets/brand/icons/cal-dark.svg"><source media="(prefers-color-scheme: light)" srcset="assets/brand/icons/cal-light.svg"><img alt="kerm-cal" src="assets/brand/icons/cal-dark.svg" width="44"></picture><br>
      <sub><strong>kerm-cal</strong><br><code>KRM-05</code></sub>
    </td>
    <td align="center" width="120">
      <picture><source media="(prefers-color-scheme: dark)" srcset="assets/brand/icons/contacts-dark.svg"><source media="(prefers-color-scheme: light)" srcset="assets/brand/icons/contacts-light.svg"><img alt="kerm-contacts" src="assets/brand/icons/contacts-dark.svg" width="44"></picture><br>
      <sub><strong>kerm-contacts</strong><br><code>KRM-06</code></sub>
    </td>
    <td align="center" width="120">
      <picture><source media="(prefers-color-scheme: dark)" srcset="assets/brand/icons/paste-dark.svg"><source media="(prefers-color-scheme: light)" srcset="assets/brand/icons/paste-light.svg"><img alt="kerm-paste" src="assets/brand/icons/paste-dark.svg" width="44"></picture><br>
      <sub><strong>kerm-paste</strong><br><code>KRM-07</code></sub>
    </td>
    <td align="center" width="120">
      <picture><source media="(prefers-color-scheme: dark)" srcset="assets/brand/icons/transfer-dark.svg"><source media="(prefers-color-scheme: light)" srcset="assets/brand/icons/transfer-light.svg"><img alt="kerm-transfer" src="assets/brand/icons/transfer-dark.svg" width="44"></picture><br>
      <sub><strong>kerm-transfer</strong><br><code>KRM-08</code></sub>
    </td>
    <td align="center" width="120">
      <picture><source media="(prefers-color-scheme: dark)" srcset="assets/brand/icons/euria-dark.svg"><source media="(prefers-color-scheme: light)" srcset="assets/brand/icons/euria-light.svg"><img alt="kerm-euria" src="assets/brand/icons/euria-dark.svg" width="44"></picture><br>
      <sub><strong>kerm-euria</strong><br><code>KRM-09</code></sub>
    </td>
  </tr>
</table>

> **Status:** **`kerm-chat` M4 — Post-MVP & Polish** + **`kerm-meet` Lot 4 (Webcam Send) Complete**. See [Roadmap](docs/roadmap.md) for current progress and upcoming milestones.

## Documentation

Each document has a single responsibility:

| Document | Purpose |
| --- | --- |
| [docs/roadmap.md](docs/roadmap.md) | Suite status, shared platform milestones, and links to per-app roadmaps |
| [docs/services/chat/roadmap.md](docs/services/chat/roadmap.md) | `kerm-chat` current state and prioritized backlog |
| [docs/services/meet/roadmap.md](docs/services/meet/roadmap.md) | `kerm-meet` current state and prioritized backlog |
| [docs/architecture.md](docs/architecture.md) | 3-layer Cargo workspace (`core` / `services` / `apps`), TEA model, and guide to adding new TUIs |
| [docs/brand.md](docs/brand.md) | 7×7 dot-matrix brand system, SVG assets, module codes, and TUI glyph conventions |
| [docs/services/chat/api.md](docs/services/chat/api.md) | Standalone team-chat HTTP API & Pusher v7 real-time protocol specification |
| [docs/services/chat/ux.md](docs/services/chat/ux.md) | `kerm-chat` TUI layout, themes, keybindings, mouse interactions, slash commands, and configuration |
| [docs/services/meet/protocol.md](docs/services/meet/protocol.md) | `kerm-meet` XMPP-over-WebSocket, MUC, Jicofo & Jingle signaling protocol specification |
| [AGENTS.md](AGENTS.md) | Engineering standards, lint guardrails, and verification workflow |

## Quick Start

```powershell
# Team chat TUI
$env:KERM_API_TOKEN = "<your-api-token>"
cargo run -p kerm-chat

# Live conferencing TUI (join or create a room directly)
cargo run -p kerm-meet -- my-room --nick Alice
```

> **Linux build note:** Building `kerm-meet` requires ALSA development headers and `libclang` for V4L2 camera bindings (`sudo apt-get install libasound2-dev libclang-dev pkg-config` on Debian/Ubuntu).

### Nix

A flake is provided at the repository root (Linux & macOS) — no manual toolchain or native dependency setup required:

```bash
# Run without installing
nix run .#kerm-chat
nix run .#kerm-meet -- my-room --nick Alice

# Or install into a profile
nix profile install .#kerm-chat .#kerm-meet
```

`nix flake check` runs the repo verification gates (rustfmt, clippy, tests, `cargo-deny` bans/licenses/sources) as flake checks, and `nix develop` opens a dev shell with the pinned nightly toolchain, `cargo-deny`, and all native dependencies preconfigured.

## Development & Pre-commit Hooks

Git hooks are not installed automatically on `git clone`. This repository uses [`prek`](https://github.com/j178/prek) (Rust-native `pre-commit` runner) with [`.pre-commit-config.yaml`](.pre-commit-config.yaml) to enforce formatting, Clippy, and DRY duplication gates (`cargo-dry4rust` AST baseline + `jscpd` token clones) before every commit:

```powershell
# Install tools once (Node.js / npx is also used for jscpd)
cargo install prek cargo-dry4rust --locked

# Activate the Git pre-commit hook in this clone
prek install

# Optional: run all hooks manually across the repository
prek run --all-files
```

The same `cargo-dry4rust` (`.dry4rust-baseline.json`) and `jscpd` (`.jscpd.json`) checks run automatically in CI (`.github/workflows/ci.yml`).

## License

Dual-licensed under MIT OR Apache-2.0.
