---
name: code-audit
description: Coordinate domain specialists and an independent adversarial challenger for a repository audit or focused investigation, and supply the review method for vertical-slice verification.
---

# Code audit

Review actual source, tests, config, and contracts across `crates/core/*`, `crates/services/*`, `crates/ui/*`, and `crates/apps/*`.

**Core principles:**
- **Strict Clean Code:** Keep Clean Code mandatory on every review (features, fixes, refactors, and docs). Any in-scope defect, regression, `AGENTS.md` violation, or genuine maintainability defect (e.g., misleading function/type naming, messy abstraction, duplication, unclear error handling) — even `Low` severity — is actionable, without inventing nitpicks on sound diffs.
- **Anti-Overengineering / YAGNI:** Never demand speculative abstractions, defensive scaffolding, or hundreds of lines of code for theoretical `<1%` edge cases without concrete reproduction or user impact. Prefer the simplest clean idiomatic solution for real invariants; handle exotic edge cases only when they actually occur or are required by the spec. **Layer Placement (`AGENTS.md` §1) takes precedence over YAGNI** even when only a single app consumes a helper on `main`: an `impl AppState` method never justifies keeping pure UI-agnostic domain/business logic (with no Ratatui/Termina/`rust_i18n`/`TextArea` dependency) inside `crates/apps/*`.

## Entry modes

Before launching any specialist or reading the whole repository, determine the mode:

- If the user did not specify an explicit mode and scope, first inspect `git status` (staged and unstaged changes) and whether `docs/issues.md` exists, then ask the user to choose the mode via a multiple-choice question (using whatever interactive question prompt is available, or plain choices if none).
- Order the choices contextually and mark the best fit as recommended:
  - When staged or unstaged changes exist, put **Slice / diff review** first as recommended (noting the detected diff scope, e.g. staged vs. unstaged), followed by **Focused standalone audit** (two-pass on the changed area), **Broad standalone audit** (full repository), and **Revalidation** (when `docs/issues.md` exists or a prior finding is being rechecked).
  - When the working tree is clean, put **Focused standalone audit** or **Broad standalone audit** first (plus **Revalidation** when `docs/issues.md` exists).

Modes:

- **Slice / diff review.** Single-pass independent audit of `git diff` (staged and/or unstaged as chosen), affected callers, and tests covering **Clean Code + Architecture & ownership + applicable domains** for a vertical slice before commit—systematically loading and verifying [`references/architecture.md`](references/architecture.md) alongside [`references/clean-code.md`](references/clean-code.md) and any applicable domain references (reports in chat / to Orchestrator; never writes `docs/issues.md`).
  - **Non-abort on mechanical failures:** If formatting, lint, or test checks fail during audit, do **not** abort early — still complete the full code and architecture audit so all issues return in a single pass.
  - **Blocking vs. `DEFERRED`:** Any defect, missing guard, edge case, regression, `AGENTS.md` violation, or genuine maintainability defect in the PR (even `Low` severity) — including any issue on a touched file (even pre-existing or inside `#[cfg(test)]`) and any unmigrated direct sibling caller — is **blocking** unless fixing it requires a large out-of-scope rewrite/new mechanism. **`DEFERRED`** (`Follow-up Candidates`, non-blocking for `VERDICT: APPROVED`) is strictly limited to real findings in **untouched** files or fixes requiring a **large out-of-scope rewrite/new mechanism**. Leave `Follow-up Candidates` empty when none exist; every listed item goes to an explicit Human Gate (never auto-opened as a GitHub issue, never silently dropped).
  - **Accepted Deferrals Ledger:** When provided an `Accepted Deferrals / No-Go Ledger`, skip listed items by default unless the latest diff introduces a new regression on them.
- **Standalone audit (focused or broad).** Two-pass pipeline: **Pass 1 (Detection)** by domain specialists → **Pass 2 (Adversarial Challenger)** by an independent subagent → coordinator writes only `CONFIRMED` findings to `docs/issues.md` (or reports in chat for report-only requests).
- **Revalidation.** Recheck the original claim, counter-evidence, owner fix, and discriminating test on the current revision.

## Pass 1 — Domain investigation (Candidates)

For a standalone audit, the coordinator inventories the scope and dispatches **one dedicated specialist per active domain** (never group multiple domains into a single specialist: focused dispatches 1 specialist per applicable domain plus 1 for Clean Code; broad dispatches 1 specialist for each of the 8 domains).

Specialists investigate source and tests directly and report **candidate findings** to the coordinator (read-only during Pass 1). Each candidate must include:
1. **Concrete mechanism & reachable trigger** in `kerm`'s actual runtime and supported callers.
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
| [Architecture & ownership](references/architecture.md) | Does code misplace UI-agnostic domain logic in `crates/apps/*` or `crates/ui/*` instead of `crates/services/*` or `crates/core/*`, violate crate boundaries, split ownership of one fact, or leak tasks/state? |
| [Performance & resources](references/performance.md) | What scales poorly, blocks the UI event loop, or retains unbounded memory/tasks under realistic chat workloads? |
| [Test effectiveness](references/tests.md) | Does a test mock away the real boundary or fail to catch a concrete regression? |
| [Documentation & contracts](references/documentation.md) | Does an active contract in `docs/` or `AGENTS.md` actively mislead a reader or contradict runtime behavior? |
| [TUI UX & accessibility](references/tui-ux.md) | Is a real user task blocked or broken across keyboard navigation, focus, resize, themes, or i18n? |

## Pass 2 — Independent Adversarial Challenger (Mandatory Gate)

Before any standalone audit finding is reported as actionable, dispatch an **independent Challenger subagent** (distinct from Pass 1 specialists) to aggressively test every candidate:

1. **Challenge reachability & threat model.** Verify whether a real user, live server response, or ordinary maintainer can actually trigger the fault in `kerm`'s real runtime (local single-user desktop TUI talking to REST + Pusher v7 endpoints). Reject hypothetical uncalled APIs, unrealistic stress extremes, and multi-tenant server claims that do not apply to a local TUI.
2. **Challenge upstream controls.** Check Rust's type system, `[workspace.lints]` (`unsafe_code`, `unwrap_used`, `expect_used`, `panic`, `allow_attributes`), `clippy.toml`, `cargo-deny`, `xtask/` (`cargo xtask check` / `cargo xtask boundaries`), pre-transport validators (`BearerToken`, `Subdomain`, `Uuid`), `quirks.rs` deserializers, and existing tests that already prevent the failure.
3. **Challenge Clean Code / DRY proportionality & YAGNI.** A shared protocol constant, `serde` quirk, validation rule, theme token, or i18n contract that can silently diverge is **`CONFIRMED`** even at 2 sites, and misplaced pure UI-agnostic domain logic in `crates/apps/*` or `crates/ui/*` (`AGENTS.md` §1 Layer Placement) is **`CONFIRMED`** even when only a single app consumes it on `main`. A valid minor cleanup with low risk is still **`CONFIRMED`** (tagged **`Low`** impact so the user decides whether to fix it). A cosmetic nit, speculative `<1%` edge-case scaffolding, or over-abstraction that adds more indirection than value is **`REJECTED`**.
4. **Issue one binary verdict per candidate:**
   - **`CONFIRMED`** — Valid finding (tagged **`High`**, **`Medium`**, or **`Low`** impact). Always recorded in `docs/issues.md` (unless report-only).
   - **`REJECTED`** — Invalid finding: false positive, already guarded by Rust/clippy/validators/tests, or counter-productive over-engineering. Dropped completely (never listed in `docs/issues.md` or as a separate limbo bucket).

A real reachable defect (secret leak, user-visible bug, terminal corruption, silent contract divergence) must never be tagged `Low`. Conversely, a sound diff needs no invented maintenance complaint.

## Handoff & `docs/issues.md` Lifecycle

- Wait for all Pass 1 specialists and Pass 2 verdicts before mutating `docs/issues.md`.
- The coordinator alone deduplicates `CONFIRMED` findings by root repair, orders them by impact/prerequisites, and writes concise entries to `docs/issues.md` (unless report-only).
- **`docs/issues.md` is a living file:** remove each issue as soon as it is fixed; when the last issue is resolved, delete `docs/issues.md` completely (no `docs/issues.md` means zero open issues).
- Present a compact summary in chat: `CONFIRMED` findings recorded in `docs/issues.md` (grouped by impact) and count of `REJECTED` candidates.
