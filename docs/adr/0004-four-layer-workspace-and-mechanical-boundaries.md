# ADR 0004: Four-Layer Workspace & Mechanical Boundary Enforcement

**Status:** Accepted (amends [ADR 0002](0002-headless-chat-core.md))

## Context

[ADR 0002](0002-headless-chat-core.md) extracted `kerm-app` and `kerm-chat-core` to keep domain logic headless, but `kerm-tui` remained under `crates/core/` alongside `kerm-core` and `kerm-app`. Keeping a terminal presentation toolkit inside `crates/core/` blurred the boundary between headless foundation crates and UI toolkits, and the dependency invariants lived only in documentation rather than automated tests.

## Decision

1. **Four-Layer Workspace (`crates/{core,services,ui,apps}/*`):** Move `kerm-tui` from `crates/core/kerm-tui` to `crates/ui/kerm-tui`, establishing four distinct layers:
   - `crates/core/*` (`kerm-core`, `kerm-app`) — 100% headless, UI-agnostic, locale-agnostic foundation utilities (`kerm-core` has zero internal dependencies).
   - `crates/services/*` (`kerm-<domain>-*`) — 100% headless, UI-agnostic, locale-agnostic domain/protocol crates; may depend only on `core/*` and same-domain `services/*`.
   - `crates/ui/*` (starting with `kerm-tui`, cleanly extensible to future UI toolkits/frontends) — shared, locale-agnostic presentation primitives; may depend only on `core/*` and `ui/*` (zero `services/*` or `rust-i18n`).
   - `crates/apps/*` — executable shells owning i18n (`locales/{en,fr}.toml`) and assembling `core/*`, `services/*`, and `ui/*` (zero `apps/*` → `apps/*` dependencies).
2. **Mechanical Enforcement (`xtask/`):** Isolate workspace verification in a zero-coupling `xtask/` tooling crate (`cargo xtask check`, `boundaries`, `release-plz`; also verified by `cargo test --workspace --locked`, `prek`, and CI) using `cargo metadata --offline --locked`:
   - Enforces layer membership (`crates/{core,services,ui,apps}/*` + `xtask/`), `kerm-<domain>-*` service naming, internal dependency directions, mutual isolation between `xtask` and all `crates/*`, and transitive external bans (`clap`, `ratatui`, `crossterm`, `keybinds`, `ratatui-textarea`, `tui-markdown`, `rust-i18n`, plus `kerm-core`'s extra bans).
   - Enforces `release-plz.toml` parity so every product crate (`core`, `services`, `ui`, `apps`) has `version_group = "kerm"`, `kerm-chat` is the sole `release = true` anchor including every other product crate in `changelog_include`, and zero stale crates or `xtask` entries appear.

## Alternatives Rejected

- **Keeping `kerm-tui` under `crates/core/` with prose rules:** Rejected because directory layout contradicted the headless `core` invariant and relied on manual review to catch transitive UI/i18n leaks.
- **Placing workspace boundary tests inside `kerm-core`:** Rejected because `kerm-core` is the innermost foundation crate and should have zero awareness of upper workspace layers or release configuration.
- **External architecture-lint tooling (e.g., `cargo-depgraph` / custom CI scripts):** Rejected to avoid extra supply-chain/tooling overhead when an offline `xtask` binary using existing workspace crates (`serde`, `serde_json`, `toml`) covers all local, `prek`, and CI runs natively.

## Consequences

- `crates/core/*` and `crates/services/*` are guaranteed 100% headless and UI-agnostic on every `cargo xtask check` and `cargo test --workspace` run, while `kerm-core` remains completely unaware of upper workspace layers.
- Adding a new product crate without registering it in `release-plz.toml` fails mechanically before merge.
- Adding future presentation toolkits or frontends under `crates/ui/*` requires zero restructuring of `core/*` or `services/*`.
- Reviewers and auditors can focus on the non-mechanical reverse invariant: preventing UI-agnostic domain logic from accumulating inside `crates/apps/*` or `crates/ui/*`.
