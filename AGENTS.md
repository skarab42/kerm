# kerm — Engineering & Agent Guidelines

Operational standards and architectural guardrails for developers and AI coding agents.

---

## 1. Development Posture

- **Pre-1.0 Active Development:** Zero backwards-compatibility constraints. Prefer clean refactors across all callers over compatibility shims, wrappers, or adapter glue.
- **Reuse Over Reinvention:** Always adopt mature, well-maintained crates over hand-rolling solved problems (Markdown rendering, text areas, scroll views, emoji lookup, dates, HTTP/WS transport). Only build custom code for `kerm`'s actual domain (protocol quirks, Pusher v7 glue, TUI state/UX).
- **KISS, DRY & SRP:** Keep production files `<= 350` lines (excluding `#[cfg(test)]`, which should move to `<module>/tests.rs` as a file grows) and split modules around coherent responsibilities rather than mechanical line-splitting. Function length, complexity, and argument limits are enforced mechanically via `clippy.toml`.
- **Layer Placement (Non-Mechanical):** 4-layer crate dependencies, headless/i18n bans, and `release-plz.toml` parity are enforced mechanically by `xtask/` (`cargo xtask check`). For the reverse direction that dependency checks cannot catch, place UI-agnostic domain/business logic, state rules, data processing, and reusable helpers in `crates/services/*` or `crates/core/*`—never in `crates/apps/*` or `crates/ui/*`.
- **Continuous Documentation Hygiene (Mandatory):** Keep project knowledge in `docs/` with zero duplication across files. **Every feature, UX change, or architectural refactor must synchronize and prune `README.md` and `docs/` (`roadmap.md`, `architecture.md`, `docs/services/<svc>/{api.md,ux.md}`) in the same task**—actively removing obsolete details, rewriting stale sections, and trimming noise rather than merely appending. Never duplicate Git commit history inside documentation; keep `docs/roadmap.md` focused on current state and remaining work. **Accepted ADRs (`docs/adr/NNNN-*.md`) are strictly immutable/forward-only:** never edit an accepted ADR's body; to evolve or replace a decision, add a new ADR (and update only the old ADR's `Status:` line to `Superseded by [NNNN](...)` when superseding).
- **Standalone Project:** All API contracts, protocol details, and fixtures must live inside this repository. Never depend on external local repositories at build, test, or runtime.
- **Immutable Quality Guardrails:** Never relax workspace lints (`Cargo.toml`), `clippy.toml`, `deny.toml`, `xtask/` checks, or supply-chain cooldowns to make checks pass—adapt the code. Fix lints instead of silencing them (any justified suppression requires `#[expect(<lint>, reason = "...")]`).
- **Token & Secret Hygiene:** Never log, print, serialize into error messages, or commit `KERM_API_TOKEN`, `KERM_*_API_TOKEN`, `IK_API_TOKEN`, `IK_AGENT_API_TOKEN`, or Pusher channel auth signatures; never log full local filesystem paths (`path.display()`)—log basenames/filenames only. For live development/testing with a separate agent account, read `IK_AGENT_API_TOKEN` from the gitignored `.env.agent` file (never commit `.env.agent`).
- **Git Staging Discipline:** Never run `git add`, `git reset`, or `git restore --staged` unless explicitly instructed by the user.

---

## 2. Rust & Workspace Invariants

- **Edition, Resolver & Cooldown:** Rust Edition `2024`, Cargo `resolver = "3"`. `.cargo/config.toml` enforces `global-min-publish-age = "7 days"` (bypass with `CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE=allow` only for urgent CVE fixes).
- **Mechanical Lint & Boundary Gates:** `[workspace.lints]` (`Cargo.toml`) denies panics in production (`unwrap_used`, `expect_used`, `panic`, `todo`, `unimplemented`), legacy `mod.rs` (`mod_module_files`), bare `#[allow(...)]`, and ignored `must_use` results; `xtask/` (`cargo xtask check`) enforces the 4-layer layout (`core` / `services` / `ui` / `apps`), headless/i18n bans, `xtask` isolation, and `release-plz.toml` parity.
- **`lib.rs` Hygiene:** Keep `lib.rs` limited to crate docs, module declarations, and intentional public re-exports—no business logic.
- **Errors & No Silent Swallowing:** Use `thiserror` in libraries and `color-eyre` in binaries. Every `Result::Err` in production code must be propagated (`?` / typed error) or explicitly logged via `tracing` (`error!` / `warn!` / `debug!`)—never swallow errors with `let _ =`, `.ok()`, `.unwrap_or_default()`, or `Err(_) => {}` without logging or a documented `#[expect(..., reason = "...")]` when genuinely infallible.
- **Internationalization (i18n):** Libraries (`crates/core/*`, `crates/services/*`, `crates/ui/*`) are strictly locale-agnostic. In `crates/apps/*`, never hardcode user-facing strings—all UI copy, command help, status text, and user-facing errors must use `rust_i18n::t!(...)` with keys kept in sync across `locales/en.toml` and `locales/fr.toml`.
- **Logging in TUI:** Never write logs to `stdout`/`stderr` while the alternate screen is active; route `tracing` output to a log file via `tracing-appender`.

---

## 3. Verification Gates (Definition of Done)

Every change must:

1. Synchronize and prune affected documentation in `README.md` and `docs/` so docs stay 100% aligned with the code.
2. Pass all automated checks:

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
$env:RUSTDOCFLAGS="-D warnings"; cargo doc --workspace --no-deps --all-features --locked
cargo xtask check
cargo nextest run --workspace --locked
cargo test --doc --workspace --locked
cargo deny check
```

When introducing or refactoring multi-site logic, also verify the DRY gates (enforced by `.pre-commit-config.yaml` via `prek` and CI):

```powershell
cargo dry4rust check --path . --exclude target --exclude tests --exclude tests.rs --exclude-tests --min-lines 6 --threshold 0.80 --baseline .dry4rust-baseline.json --max-exact 0 --max-near 0
npx --yes jscpd crates
```

---

## 4. Documentation Map (Read On Demand)

Consult only the document relevant to your current task:

| Scope | Document |
| --- | --- |
| Documentation portal (all docs by audience) | [`docs/README.md`](docs/README.md) |
| Suite status, parity waves & GitHub Issues backlog links | [`docs/roadmap.md`](docs/roadmap.md) |
| Workspace layers, TEA architecture & adding TUIs | [`docs/architecture.md`](docs/architecture.md) |
| Architecture Decision Records (keymap boundaries, headless chat core & 4-layer workspace) | [`docs/adr/README.md`](docs/adr/README.md) |
| Brand system, 7×7 glyphs, SVG assets & module codes | [`docs/brand.md`](docs/brand.md) |
| Keybinding presets (`default`/`vim`/`vscode`) & custom `keymaps/*.toml` | [`docs/keybindings.md`](docs/keybindings.md) |
| Chat REST API & Pusher v7 protocol | [`docs/services/chat/api.md`](docs/services/chat/api.md) |
| Official kChat feature reference & `kerm-chat` parity matrix | [`docs/services/chat/kchat-parity.md`](docs/services/chat/kchat-parity.md) |
| Headless chat core (`kerm-chat-core`) & workspace boundaries | [`docs/services/chat/headless-core.md`](docs/services/chat/headless-core.md) |
| `kerm-chat` layout, commands, mouse & themes | [`docs/services/chat/ux.md`](docs/services/chat/ux.md) |
| Meet XMPP-over-WebSocket, MUC & Jingle protocol | [`docs/services/meet/protocol.md`](docs/services/meet/protocol.md) |
