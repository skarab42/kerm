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

https://github.com/user-attachments/assets/cb451e86-20f4-4cca-9af4-c2dfd1799e9e

## The Suite

### Shipping Today

| | Module | Code | What it does |
| :---: | --- | :---: | --- |
| <picture><source media="(prefers-color-scheme: dark)" srcset="assets/brand/icons/chat-dark.svg"><source media="(prefers-color-scheme: light)" srcset="assets/brand/icons/chat-light.svg"><img alt="kerm-chat" src="assets/brand/icons/chat-dark.svg" width="38"></picture> | **`kerm-chat`** | `KRM-01` | Team-chat TUI — workspace/channel sidebar, unread badges, author-grouped Markdown stream, real-time Pusher sync, threads, drafts & scheduled messages, rich media, custom `.toml` themes (`<config_dir>/kerm/themes/`, `/theme new` & `/theme edit`), configurable keymaps (`default`/`vim`/`vscode` + custom `<config_dir>/kerm/keymaps/` with `/keymap new`, `edit`, `update`), and keyboard-first `/commands`. |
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

> **Status:** **`kerm-chat` M4 — Post-MVP & Polish** + **`kerm-meet` Lots 0–5 Complete**. See [Roadmap](docs/roadmap.md) for current progress and upcoming milestones.

## Documentation

Each document has a single responsibility:

| Document | Purpose |
| --- | --- |
| [docs/roadmap.md](docs/roadmap.md) | Suite status, shipped highlights, and GitHub Issues backlog filters |
| [docs/architecture.md](docs/architecture.md) | 4-layer Cargo workspace (`core` / `services` / `ui` / `apps`), TEA model, and guide to adding new TUIs |
| [docs/adr/README.md](docs/adr/README.md) | Architecture Decision Records (keymap boundaries, headless chat core & 4-layer workspace) |
| [docs/keybindings.md](docs/keybindings.md) | Configurable keybinding presets (`default`, `vim`, `vscode`), custom `keymaps/*.toml` profiles, and action reference |
| [docs/brand.md](docs/brand.md) | 7×7 dot-matrix brand system, SVG assets, module codes, and TUI glyph conventions |
| [docs/services/chat/api.md](docs/services/chat/api.md) | Standalone team-chat HTTP API & Pusher v7 real-time protocol specification |
| [docs/services/chat/kchat-features.md](docs/services/chat/kchat-features.md) | Exhaustive reference catalog of official kChat (`webapp-kChat` & `desktop-kChat`) features for parity tracking |
| [docs/services/chat/headless-core.md](docs/services/chat/headless-core.md) | Headless chat core (`kerm-chat-core`) & workspace boundaries specification |
| [docs/services/chat/ux.md](docs/services/chat/ux.md) | `kerm-chat` TUI layout, themes, mouse interactions, slash commands, and configuration |
| [docs/services/meet/protocol.md](docs/services/meet/protocol.md) | `kerm-meet` XMPP-over-WebSocket, MUC, Jicofo & Jingle signaling protocol specification |
| [AGENTS.md](AGENTS.md) | Engineering standards, lint guardrails, and verification workflow |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Contributor workflow, commit conventions, and pre-commit setup |

## Install

### Quick Install (Linux, macOS & Windows)

Install prebuilt binaries from the latest [GitHub Release](https://github.com/skarab42/kerm/releases/latest) (no Rust toolchain required):

**Linux & macOS:**
```sh
# kerm-chat
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/skarab42/kerm/releases/latest/download/kerm-chat-installer.sh | sh

# kerm-meet
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/skarab42/kerm/releases/latest/download/kerm-meet-installer.sh | sh
```

**Windows (PowerShell):**
```powershell
# kerm-chat
powershell -ExecutionPolicy Bypass -c "irm https://github.com/skarab42/kerm/releases/latest/download/kerm-chat-installer.ps1 | iex"

# kerm-meet
powershell -ExecutionPolicy Bypass -c "irm https://github.com/skarab42/kerm/releases/latest/download/kerm-meet-installer.ps1 | iex"
```

Then run:
```bash
kerm-chat
kerm-meet my-room --nick Alice
```

- **Linux (`x86_64`):** requires `libasound2` (ALSA) for `kerm-meet` audio.
- **macOS (`aarch64`):** binaries are unsigned — on first launch run `xattr -d com.apple.quarantine $(which kerm-chat kerm-meet)`.
- **Windows (`x86_64`):** binaries are unsigned — click *More info → Run anyway* if SmartScreen prompts.
- Manual `.tar.xz` / `.zip` archives and SHA-256 checksums are also available on the [Releases](https://github.com/skarab42/kerm/releases/latest) page.
- **Self-update:** Run `kerm-chat --update` / `kerm-meet --update` (or `/update` inside the TUI) for SHA-256-verified in-place updates with release notes (or a package-manager upgrade hint on Nix/Cargo/Homebrew). Passive background checks default to daily and can be disabled with `KERM_NO_UPDATE_CHECK=1` or `/update off`.

### Nix (Linux & macOS)

```bash
# Run without installing
nix run github:skarab42/kerm#kerm-chat
nix run github:skarab42/kerm#kerm-meet -- my-room --nick Alice

# Or install into your profile
nix profile install github:skarab42/kerm#kerm-chat github:skarab42/kerm#kerm-meet
```

## Development

### Build from Source

```powershell
# Team chat TUI
$env:KERM_API_TOKEN = "<your-api-token>"
cargo run -p kerm-chat

# Live conferencing TUI
cargo run -p kerm-meet -- my-room --nick Alice
```

- **Linux:** install ALSA and `libclang` headers (`sudo apt-get install libasound2-dev libclang-dev pkg-config`).
- **Nix:** `nix develop` opens a preconfigured dev shell; `nix flake check` runs an offline subset of the verification gates (`fmt`, `clippy`, `test`, and offline `cargo deny` for `bans`/`licenses`/`sources`) — see [CONTRIBUTING.md](CONTRIBUTING.md) for the full gate list.

### Pre-commit Hooks

Git hooks are not installed automatically on `git clone`. Activate [`prek`](https://github.com/j178/prek) once to run `cargo fmt`, `cargo clippy`, `cargo doc`, `cargo xtask check`, `cargo-dry4rust`, and `jscpd` before every commit:

```powershell
cargo install prek cargo-dry4rust --locked
prek install
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for the PR workflow and commit conventions.

## License

Dual-licensed under MIT OR Apache-2.0.
