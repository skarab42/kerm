# Clean Code and maintainability

Apply Clean Code judgment to features, fixes, refactors, tests, and active documentation so fixes match production quality without drifting into dogmatic over-abstraction.

- **Coupled contracts vs incidental similarity.** Distinguish a **shared authority** (kChat wire schema, PHP quirk deserializer, Pusher protocol constant, `Theme` token, i18n key, or behavioral policy that silently diverges if one site changes) from **incidental local similarity** (two short, independent snippets with separate reasons to change). Flag coupled authorities even at 2 sites; do not force abstractions that couple unrelated code or obscure readability.
- **Boundaries, dead code, and Rust hygiene.** Reject bare `#[allow(...)]` (only justified `#[expect(..., reason = "...")]` is permitted), panicking paths (`unwrap`, `expect`, `panic!`, `todo!`), lossy numeric casts, silent `let _ = ...` that swallow recoverable errors without justification, compatibility shims, `utils`/`helpers` dumps, hardcoded user-facing strings in `crates/kirck` (must use `rust_i18n::t!`), and hardcoded colors in widgets (must use `Theme`). Before calling code dead, verify public crate exports and test targets.
- **Reuse over reinvention.** Flag custom re-implementations of solved problems when a mature, audited crate already fits `kirck`'s stack (Markdown, textarea, scrollview, emoji lookup, dates, HTTP/WS).
- **Simplification and diagnostics.** Simplify duplicated branches only when distinct failure diagnostics (both user-facing localized errors and structured `tracing` logs) and recovery choices are preserved.
- **Mechanical ceilings & guardrails.** Respect immutable quality configs (`Cargo.toml` `[workspace.lints]`, `clippy.toml` `<= 50` lines / complexity `<= 10` / `<= 5` args, `rustfmt.toml`, `deny.toml`, `.cargo/config.toml` 7-day publish-age cooldown, modern module layout without `mod.rs`, `lib.rs` hygiene).

## Trace a concrete change

When a delivery shares behavior, consolidates copies, or introduces a second implementation of an existing policy:
1. Pick one realistic edit to that policy and list the maintained sites that must change together.
2. Confirm that one canonical owner drives those sites (or that separate sites genuinely own independent policies).
3. Record any unresolved ownership split before approving the change.
