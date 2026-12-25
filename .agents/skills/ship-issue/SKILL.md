---
name: ship-issue
description: Orchestrate end-to-end delivery for kerm issues and features across three separated roles (Orchestrator, Implementer, Independent Auditor) and three entry flows (External Triage, Bug Fix, Feature Delivery).
---

# Ship Issue & Feature Delivery

End-to-end delivery workflow for `kerm`. Strictly obeys `AGENTS.md` and composes with sibling skills (`code-audit`, `tui-design`) without duplicating their rules.

**Harness-agnostic:** Use whatever tools your harness provides for file access, terminal execution, web search, interactive user prompts, and subagent delegation. Never assume a specific agent runtime.

---

## Hard Rules (Non-Negotiable)

1. **Strict role separation & automated-gate handoff — Orchestrator NEVER edits repository files:**
   - **Orchestrator (main agent):** Only orchestrates, frames factual context, verifies Implementer automated gates passed before spawning an Auditor, enforces human gates, mediates Implementer ↔ Auditor loops, and writes the final summary. **NEVER** edits or creates repository files (code, tests, or docs) and **NEVER** self-audits.
   - **Implementer (delegated subagent):** Performs all repository edits (code, tests, docs) from the approved spec/repro or audit findings, and **MUST run and pass all automated verification gates** (`prek run --all-files`, `cargo nextest run --workspace --locked`, `cargo test --doc --workspace --locked`, `cargo deny check`) **before handing off to the Orchestrator**.
   - **Independent Auditor (delegated adversarial subagent, unprimed):** Runs `.agents/skills/code-audit/SKILL.md` in **Slice / diff review** mode—systematically loading and verifying `references/architecture.md` alongside `references/clean-code.md` and any applicable domain references (obeying its blocking vs. `DEFERRED`, YAGNI, and non-abort-on-mechanical-failure rules; reporting directly to the Orchestrator; never mutating `docs/issues.md`), extended to affected callers, siblings, and whole-app integration—plus `.agents/skills/tui-design/SKILL.md` whenever UI/UX is touched.
2. **Fail-stop on delegation failure:** If a subagent fails, terminates, or cannot be relaunched cleanly, **STOP immediately and report the block to the user**. Never fall back to self-verification or direct edits.
3. **Exclusive Auditor verdict, `DEFERRED` separation & 3-round convergence cap:**
   - **Only the Independent Auditor can approve.** Every audit MUST end with an explicit binary verdict: `VERDICT: APPROVED` or `VERDICT: NEEDS_FIX`.
   - Every valid finding MUST be handled: any defect, missing guard, edge case, regression, `AGENTS.md` violation, or genuine clean-code/maintainability defect introduced by or directly affecting the new code in the PR (even `Low` severity) is **blocking** (`VERDICT: NEEDS_FIX`) and fixed in the PR. Genuine out-of-scope or pre-existing **`DEFERRED`** findings (reported in a separate `Follow-up Candidates` section) **NEVER** block `VERDICT: APPROVED`, and are **automatically** converted into follow-up GitHub issue(s) (grouping tiny related refactors into a single issue, after checking existing open issues for duplicates) without asking the user whether to open them. Before accepting any finding as `DEFERRED` and opening a follow-up issue, the Orchestrator MUST verify it against the current issue's acceptance criteria—if it falls under those criteria, treat it as in-scope and fix it in the PR instead of deferring.
   - On `VERDICT: NEEDS_FIX` (or after any follow-up refactor): send fixes to the Implementer, then spawn a **fresh** unprimed Independent Auditor. **Cap the loop at 3 rounds:** if Round 3 still returns `NEEDS_FIX`, **STOP** and escalate to the Human Gate with the diff, remaining findings, and trade-offs.
   - Never propose or perform commit, push, or PR without `VERDICT: APPROVED`.
4. **Zero bias & Round 2+ Accepted Deferrals Ledger:**
   - Pass **only factual scope** (issue with acceptance criteria verbatim—never narrowed to a subset of file names, approved spec/repro + Non-Goals, changed file list, `git diff`). **NEVER** tell a fresh Auditor what bugs were fixed, which files are suspect, or what to re-verify—it must re-audit blindly from scratch.
   - Starting at Round 2+, also pass a compact factual **Accepted Deferrals / No-Go Ledger** listing items already triaged as `DEFERRED` or `NO-GO` in prior rounds, instructing the fresh Auditor to skip them by default unless the latest diff introduces a new regression on them.
5. **Assume you are never up to date, enforce reuse/layering & Anti-Overengineering / YAGNI:**
   - Search the web as of the current date for crates, protocols, algorithms, tooling, or OS/terminal quirks (cite sources). Both Implementer and Auditor MUST verify: no reinvented wheel (existing `kerm-core`/`kerm-app`/`kerm-tui` primitives or mature ecosystem crates), proper layer placement (`core` / `services` / `ui` / `apps`), and shared helpers mutualized where appropriate.
   - **Anti-Overengineering / YAGNI (Implementer & Auditor):** Do not add or demand speculative abstractions, defensive scaffolding, or hundreds of lines of code for theoretical `<1%` edge cases without concrete reproduction or user impact. Prefer the simplest clean idiomatic solution for real invariants; handle exotic edge cases when they actually occur or are required by the spec. **Layer Placement (`AGENTS.md` §1) takes precedence over YAGNI** even when only a single app consumes a helper on `main`: an `impl AppState` method never justifies keeping pure UI-agnostic domain/business logic (with no Ratatui/Crossterm/`rust_i18n`/`TextArea` dependency) inside `crates/apps/*`.
6. **Issue-scoped PRs & release hygiene:** Keep changes strictly scoped to the approved issue and direct supporting refactors; expanding scope requires explicit user approval. **NEVER manually edit `CHANGELOG.md`** (managed by `release-plz`).
7. **Human gates are mandatory:** Never code from an ambiguous spec, never post external-user triage replies or public PR/issue comments on other people's issues without user approval (internal follow-up GitHub issues for `DEFERRED` audit findings are created automatically per Hard Rule #3), and never stage/commit/push/merge without explicit user instruction.

---

## Entry Flow Selection & Issue Lifecycle

When invoked without an issue number, list open GitHub issues sorted by priority (`priority:p0` → `p1` → `p2` → `p3`) showing their `area:*` and `status:*` labels so any contributor or agent can pick the highest-value item immediately.

- **Flow 1 — External Issue Triage:** Unvetted issue opened by an external user or colleague.
- **Flow 2 — Bug Fix:** Reproducible defect (internal or triaged external issue).
- **Flow 3 — Feature / Roadmap Delivery:** New capability, UX change, or architectural evolution.

### Orthogonal Label Taxonomy & Automatic Transitions
GitHub Issues are the single source of truth for the backlog (`docs/roadmap.md` stays high-level). Keep labels aligned across three axes:
- **Area:** `area:chat`, `area:meet`, `area:platform`, `area:infra`
- **Priority:** `priority:p0` (critical), `priority:p1` (next/quick win), `priority:p2` (active backlog), `priority:p3` (exploratory)
- **Status:** `status:triage` → `status:ready` → `status:in-progress` (or `status:blocked`)
- **Automatic transitions:**
  - When creating `fix/<N>-...` or `feat/<N>-...`: `gh issue edit <N> --add-label status:in-progress --remove-label status:ready --remove-label status:triage`.
  - When blocked on a decision or dependency: add `status:blocked`.
  - When the PR closes `#<N>`: `.github/workflows/issue-status.yml` strips all `status:*` labels automatically.

---

## Flow 1 — External Issue Triage

Never jump straight into code on an unvetted external issue.

1. Read the full issue and comments (e.g., via `gh issue view <N> --comments` or your harness's GitHub integration), relevant source files, and `docs/roadmap.md`.
2. Challenge objectively: usage question or already supported? Missing repro/version/OS/terminal? Overlaps an existing issue? Out of scope / no-go? Or valid for Flow 2 / Flow 3?
3. **Standardize user issues:** If the user did not follow the repo's issue format (e.g. non-English or vague title, missing structured problem/repro/acceptance summary, missing labels), prepare:
   - A normalized, clear English title (preserving the user's intent).
   - Orthogonal labels (`bug`/`enhancement`, `area:*`, `priority:*`, `status:ready` or `status:triage`).
   - A concise structured triage/spec comment (never silently overwrite or erase the author's original message).
4. **Human Gate:** Present the factual assessment, proposed normalized title/labels, and drafted GitHub reply/triage comment (if warranted). Wait for the user's decision before editing the issue, commenting, closing, or starting work.

---

## Flow 2 — Bug Fix

1. **Scope Escalation Check:** If fixing the bug introduces a new UI/UX component, a new wire/domain model, or spans multiple workspace layers (`core`/`services`/`ui`/`apps`), run **Flow 3 Phase 1** (mini-Spec + Pre-shot reuse/layering + `tui-design` if UI + Human Gate) before Step 3 (still keeping the Red test in Step 2).
2. **Branch & Reproduce First (Red):** Create `fix/<N>-<short-slug>` from an up-to-date `main` and mark `#<N>` as `status:in-progress` (removing `status:ready`/`status:triage`). Delegate to an Implementer subagent to add the smallest discriminating regression test at the real boundary and confirm it **fails** before any production edit.
3. **Fix Cleanly (Green):** Implementer fixes the root cause (respecting `AGENTS.md` reuse, layering, YAGNI, and file/function guardrails) and passes all automated gates (`prek run --all-files`, `cargo nextest run --workspace --locked`, `cargo test --doc --workspace --locked`, `cargo deny check`) before handing off to the Orchestrator.
4. **Independent Audit Loop:** After verifying gates passed, Orchestrator spawns an unprimed Independent Auditor (Hard Rules #3–#5) and loops with Implementer + fresh Auditor (passing the Round 2+ Accepted Deferrals Ledger) until `VERDICT: APPROVED` (max 3 rounds before Human Gate escalation).
5. **Finalize:** Run Synchronization & Delivery below.

---

## Flow 3 — Feature / Roadmap Delivery ("Make it work, then make it right")

### Phase 1 — Research, Spec & Pre-shot (Mandatory Human Gate)

1. **Research & Spike:** Inspect affected crates and contracts (`docs/architecture.md`, `docs/services/<svc>/{api,ux,protocol,headless-core,kchat-parity}.md`, `docs/keybindings.md`). Search the web at the current date for crates, protocols, or best practices (cite sources). Load `.agents/skills/tui-design/SKILL.md` for any UI/UX change. Run a small throwaway spike if feasibility is uncertain.
2. **Draft an actionable spec** covering:
   - **User Scenario (user-facing UX features only):** 1–3 sentences anchoring the user workflow. Omit for refactors or internal/protocol work.
   - **Goal & Non-goals:** Exact observable behavior and explicit out-of-scope boundaries.
   - **Pre-shot Reuse, Layering & Cleanup:** Existing `kerm-core`/`kerm-app`/`kerm-tui` primitives or crates to reuse, target workspace layer for each new unit, code to rewrite/replace, and glue/dead code to delete.
   - **Vertical Slices:** Ordered, independently testable slices (each mapping cleanly to 1 atomic commit) with affected layers (`core` → `services` / `ui` → `apps`), data/state contracts, and edge cases.
   - **Acceptance Criteria & Verification:** Concrete tests and observable checks per slice.
3. **Challenge & Human Gate:** Surface trade-offs, open questions, and risks directly to the user. Wait for explicit approval before coding.
4. **Persist Spec, Issue & Branch:**
   - Persist the approved spec in the **GitHub Issue** (body or structured comment—never in a `docs/specs/` folder in Git). Open an issue first if starting from the roadmap.
   - **ADRs (strictly forward-only, rare):** Never write retroactive ADRs. Only add a short `docs/adr/NNNN-short-slug.md` (~25 lines: `Status`, `Context`, `Decision`, `Alternatives rejected`, `Consequences`) when a **new** decision is (1) cross-cutting or costly to reverse, (2) had at least two credible alternatives, and (3) will matter in 6 months. Maintain `docs/adr/README.md` as a 1-line-per-ADR index separating `Accepted` from `Superseded`. To replace a prior ADR, create the new ADR (`Supersedes: NNNN`) and update **only** the old ADR's `Status` line to `Superseded by [NNNN](...)`.
   - Create `feat/<N>-<short-slug>` from an up-to-date `main` and mark `#<N>` as `status:in-progress` (removing `status:ready`/`status:triage`).

### Phase 2 & Phase 3 — Per-Slice Implementation, Audit & Human Gate

Before launching any subagent, the Orchestrator creates a live task list containing every approved vertical slice from Phase 1. Execute **strictly one vertical slice at a time** (never batch multiple slices into one Implementer pass):

1. **Implement ("Make it work"):** Delegate **only the current slice** to an Implementer subagent with the approved spec and factual codebase pointers. No Pass 1 TDD ceremony: implement cleanly with solid unit/integration tests within `AGENTS.md` guardrails, verifying reuse and correct layer placement, and pass all automated gates (`prek run --all-files`, `cargo nextest run --workspace --locked`, `cargo test --doc --workspace --locked`, `cargo deny check`) before handing off.
2. **Independent Audit ("Make it right"):** After verifying Implementer gates passed, spawn an unprimed Independent Auditor with **factual context only** (Hard Rules #3–#5) to check integration, DRY, SRP, reuse, layering, exhaustiveness, error handling, i18n parity, `tui-design` if UI, scaling, and YAGNI. On `VERDICT: NEEDS_FIX`, loop with Implementer + fresh Auditor (passing the Round 2+ Accepted Deferrals Ledger) up to 3 rounds before escalating to the Human Gate.
3. **Slice Human Gate (Test & Commit):** Once the slice reaches `VERDICT: APPROVED`, present it to the user to test, review, and decide whether to commit that slice (1 atomic, compiling, bisectable Conventional Commit) or rework it. **Never start the next slice before the user's decision.**

---

## Synchronization & Delivery (Flows 2 & 3)

1. **Documentation & Skill Sync (delegated to Implementer, verified by Auditor):**
   - Check every contract doc matching touched layers: `services/*` → `api.md` / `protocol.md`, `kerm-chat-core` / `kerm-app` public APIs → `docs/services/chat/headless-core.md`, `kerm-chat` features/fixes → `docs/services/chat/kchat-parity.md` (flip parity badges), `apps/*/ui` → `ux.md` (and `docs/keybindings.md` for keymap changes), `core/*` / `ui/*` → `architecture.md`, plus `README.md`, `docs/README.md` (when adding/renaming docs), and `docs/roadmap.md` (and `AGENTS.md` / skills only when genuinely warranted).
   - Adding needed clarity and pruning obsolete/dispersed details are equally valued: keep every doc concise, accurate, and single-source.
2. **Final Verification Gates (must pass after the last edit, before `VERDICT: APPROVED`):**
   - `prek run --all-files` (`cargo fmt`, `cargo clippy`, `cargo doc`, `cargo xtask check`, `cargo dry4rust`, `jscpd`)
   - `cargo nextest run --workspace --locked`
   - `cargo test --doc --workspace --locked`
   - `cargo deny check`
   - If `.dry4rust-baseline.json` changed, regenerate cleanly via `cargo dry4rust baseline` (never hand-edit) and verify zero test leaks and zero false negatives.
3. **Follow-up Issues for `DEFERRED` Audit Findings (automatic):**
   - Convert every genuine out-of-scope or pre-existing `DEFERRED` finding from the audit's `Follow-up Candidates` section into follow-up GitHub issue(s) automatically (after checking existing open issues for duplicates, grouping tiny related refactors into a single issue) with appropriate `area:*`, `priority:*`, and `status:ready` labels, and link them in the final session report.
4. **Atomic Commits & Pull Request (only after `VERDICT: APPROVED` and explicit user go):**
   - Commit clean, testable vertical slices using Conventional Commits (`feat(...)`, `fix(...)`, `refactor(...)`, `docs(...)`).
   - Push the branch, open an English PR referencing `Closes #<N>`, watch CI to green, and deliver a concise final session report (what shipped, audit catches fixed, verification status, created follow-up issues).
