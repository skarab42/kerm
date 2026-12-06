---
name: code-audit
description: Coordinate domain specialists and an independent adversarial challenger for a repository audit or focused investigation, and supply the review method for vertical-slice verification.
---

# Code audit

Review actual source, tests, config, and contracts across `crates/kchat-api`, `crates/kchat-realtime`, and `crates/kirck`. Keep Clean Code mandatory on every review (features, fixes, refactors, and docs) so repairs never degrade codebase quality—without inventing nitpicks on sound diffs.

## Entry modes

- **Standalone audit (broad or focused).** Two-pass pipeline: **Pass 1 (Detection)** by domain specialists → **Pass 2 (Adversarial Challenger)** by an independent subagent → coordinator writes only `CONFIRMED` findings to `docs/issues.md` (or reports in chat for report-only requests).
- **Slice / diff review.** Single-pass independent audit of `git diff`, affected callers, and tests covering **Clean Code + applicable domains** for a vertical slice before commit (reports in chat; never writes `docs/issues.md`).
- **Revalidation.** Recheck the original claim, counter-evidence, owner fix, and discriminating test on the current revision.

## Pass 1 — Domain investigation (Candidates)

For a standalone audit, the coordinator inventories the scope and dispatches domain specialists (focused: applicable domains + Clean Code; broad: group related domains into 3–4 cohesive specialist passes or 1 per active domain).

Specialists investigate source and tests directly and report **candidate findings** to the coordinator (read-only during Pass 1). Each candidate must include:
1. **Concrete mechanism & reachable trigger** in `kirck`'s actual runtime and supported callers.
2. **Affected sites** (owner, sibling writers, downstream consumers).
3. **Observable consequence** (bug, security/secret leak, terminal corruption, data loss, or coupled contract that silently diverges on edit).
4. **Discriminating closure check** (the smallest test or observation that fails before and passes after).

### Domain lenses

Load only the references applicable to the scope (always include Clean Code):

| Domain | Core question |
| --- | --- |
| [Clean Code & maintainability](references/clean-code.md) | Does a duplicated contract/policy couple edits silently, or does a simplification lose distinct behavior/diagnostics? |
| [Security & privacy](references/security.md) | Can an untrusted server payload, terminal sequence, or unredacted secret cross an actual trust boundary? |
| [Correctness & reliability](references/correctness.md) | Which real state transition fails under async overlap, WebSocket reconnect, cancellation, or API error? |
| [Architecture & ownership](references/architecture.md) | Does code violate crate boundaries (`kchat-api` / `kchat-realtime` / `kirck`), split ownership of one fact, or leak tasks/state? |
| [Performance & resources](references/performance.md) | What scales poorly, blocks the UI event loop, or retains unbounded memory/tasks under realistic chat workloads? |
| [Test effectiveness](references/tests.md) | Does a test mock away the real boundary or fail to catch a concrete regression? |
| [Documentation & contracts](references/documentation.md) | Does an active contract in `docs/` or `AGENTS.md` actively mislead a reader or contradict runtime behavior? |
| [TUI UX & accessibility](references/tui-ux.md) | Is a real user task blocked or broken across keyboard navigation, focus, resize, themes, or i18n? |

## Pass 2 — Independent Adversarial Challenger (Mandatory Gate)

Before any standalone audit finding is reported as actionable, dispatch an **independent Challenger subagent** (distinct from Pass 1 specialists) to aggressively test every candidate:

1. **Challenge reachability & threat model.** Verify whether a real user, live Infomaniak kChat server response, or ordinary maintainer can actually trigger the fault in `kirck`'s real runtime (local single-user desktop TUI talking to Infomaniak kChat REST + Pusher v7). Reject hypothetical uncalled APIs, unrealistic stress extremes, and multi-tenant server claims that do not apply to a local TUI.
2. **Challenge upstream controls.** Check Rust's type system, `[workspace.lints]` (`unsafe_code`, `unwrap_used`, `expect_used`, `panic`, `allow_attributes`), `clippy.toml`, `cargo-deny`, pre-transport validators (`BearerToken`, `Subdomain`, `Uuid`), `quirks.rs` deserializers, and existing tests that already prevent the failure.
3. **Challenge Clean Code / DRY proportionality.** A shared protocol constant, `serde` quirk, validation rule, theme token, or i18n contract that can silently diverge is **`CONFIRMED`** even at 2 sites. A local micro-copy or cosmetic nit whose abstraction adds more indirection than value is **`REJECTED`** or **`DOWNGRADED`**.
4. **Issue one verdict per candidate:**
   - **`CONFIRMED`** — Real, reachable defect or coupled contract drift. Actionable for immediate fix or roadmap tracking.
   - **`DOWNGRADED`** — Valid improvement or minor cleanup, not urgent enough to block current work. Reported in summary only.
   - **`REJECTED`** — False positive, already guarded by Rust/clippy/validators/tests, or theoretical over-engineering. Dropped with counter-evidence.

A real reachable defect (secret leak, user-visible bug, terminal corruption, silent contract divergence) must never be downgraded as "low impact". Conversely, a sound diff needs no invented maintenance complaint.

## Handoff & `docs/issues.md` Lifecycle

- Wait for all Pass 1 specialists and Pass 2 verdicts before mutating `docs/issues.md`.
- The coordinator alone deduplicates `CONFIRMED` findings by root repair, orders them by impact/prerequisites, and writes concise entries to `docs/issues.md` (unless report-only).
- **`docs/issues.md` is a living file:** remove each issue as soon as it is fixed; when the last issue is resolved, delete `docs/issues.md` completely (no `docs/issues.md` means zero open issues).
- Present a compact summary in chat: `CONFIRMED` findings recorded in `docs/issues.md`, `DOWNGRADED` items (if any), and count of `REJECTED` candidates.
