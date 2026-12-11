# kerm Suite Roadmap

High-level status and shared-platform roadmap across the `kerm` suite. Per-app details live in each service's dedicated roadmap so every document stays focused and free of duplication.

---

## Suite Status

| App | Code | Status | Dedicated Roadmap |
| --- | :---: | --- | --- |
| **`kerm-chat`** | `KRM-01` | M4 — Post-MVP & Polish | [`docs/services/chat/roadmap.md`](services/chat/roadmap.md) |
| **`kerm-meet`** | `KRM-02` | Lot 4 (Webcam Send) Complete | [`docs/services/meet/roadmap.md`](services/meet/roadmap.md) |
| **Packaging & CI** | — | Nix flake (Linux + macOS), GitHub Actions matrix (Linux, Windows, macOS), `prek` + `cargo-dry4rust`/`jscpd` DRY gates, multi-OS binary releases | — |

---

## Shared Platform (`kerm-core` & `kerm-tui`)

### Shipped
- 3-layer Cargo workspace (`core` / `services` / `apps`), Rust Edition 2024, 7-day supply-chain cooldown, strict Clippy/deny gates, `en`/`fr` i18n with key-parity tests.
- `kerm-core`: redacted `BearerToken`, hierarchical `SecretStore` (`KERM_<SVC>_API_TOKEN` → `KERM_API_TOKEN`), sectioned `config.toml`, shared HTTP helpers.
- `kerm-tui`: built-in themes (`charm`, `tokyo`, `laurent`, `light`, `NO_COLOR`), `TerminalSession`, VT100 render post-passes, shared composer input helpers (`Alt`/`Ctrl+Backspace` & `Delete` word deletion), Halfblocks + Kitty/Sixel HD graphics, logging, and i18n helpers.

### Upcoming (Prioritized)
1. **Configurable Keybindings & Presets (`#1`):** Decouple semantic actions from physical keys in `kerm-tui` with built-in presets (`default`, `vim`, `vscode`) and user overrides in `<config_dir>/kerm/keybindings.toml`, including direct pane jumping (`Alt+1..5` + `1..5` outside composers) so users never have to cycle 5 panes with `Tab`.
2. **Terminal & OS Notifications + Focus Tracking:** Enable `crossterm` focus events (`FocusGained` / `FocusLost`), dynamic terminal tab title badge (`(N) kerm-chat` via OSC 0), terminal bell (`\x07`), and zero-dependency native OS notifications via terminal escape sequences (OSC 9 / OSC 99 / OSC 777 — works across Windows Terminal, iTerm2, Kitty, WezTerm, Ghostty, and SSH), with `notify = "mentions" | "all" | "off"` in `config.toml` and mute/focus filtering.
3. **Custom User Themes:** Load user-defined `.toml` theme files from `<config_dir>/kerm/themes/` for all `kerm` apps.
4. **OS Keychain Backend (`kerm-core`):** Implement `keyring` backend behind `[auth] backend = "auto" | "keyring" | "env"` for all `kerm` apps.

---

## Release & Repository Industrialization (Upcoming)

- **GitHub Project Templates & Governance:** Override default repo templates with project-specific `.github/ISSUE_TEMPLATE/` (`bug_report.yml`, `feature_request.yml`, `config.yml`), `.github/PULL_REQUEST_TEMPLATE.md`, `CONTRIBUTING.md`, and a `main` branch protection ruleset (PR + green CI + Squash & Merge).
- **Industrial `v0.1.x` Releases (`release-plz` + `cargo-dist`):** Replace rolling `canary` / manual release scripting with automated `v0.1.x` versioned releases (automatic `Cargo.toml` version bump, `CHANGELOG.md`, GitHub Releases, multi-OS binaries, and one-liner installers).
- **README User vs Developer Split:** Keep `README.md` minimal while clearly separating **User Installation** (GitHub Releases + Nix) from **Developer Setup** (build from source + `prek`).
