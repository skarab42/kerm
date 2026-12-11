---
name: ship-issue
description: Orchestrate end-to-end delivery for kerm issues and features across three separated roles (Orchestrator, Implementer, Independent Auditor) and three entry flows (External Triage, Bug Fix, Feature Delivery).
---

# Ship Issue & Feature Delivery

End-to-end delivery workflow for `kerm`. Strictly obeys `AGENTS.md` and composes with sibling skills (`code-audit`, `tui-design`) without duplicating their rules.

**Harness-agnostic:** Use whatever tools your harness provides for file access, terminal execution, web search, interactive user prompts, and subagent delegation. Never assume a specific agent runtime.

---

## Core Principles

1. **Three strictly separated roles:**
   - **Orchestrator (main agent):** Drives the workflow, frames **factual, unbiased context** for subagents, mediates Implementer ↔ Auditor round-trips, enforces human decision gates (challenging ambiguities, trade-offs, or blocks), and delivers the final summary. Does not implement and self-audit in the same context.
   - **Implementer (delegated subagent):** Executes cleanly from the approved spec or failing regression test, runs automated verification gates, and applies targeted audit fixes.
   - **Independent Auditor (delegated adversarial subagent, unprimed):** Receives factual scope/diff/integration context without the Implementer's rationale. Runs `.agents/skills/code-audit/SKILL.md` in **Slice / diff review** mode (reporting directly to the Orchestrator; never mutating `docs/issues.md`), extending inspection beyond the raw diff to affected callers, siblings, and whole-app integration (DRY, SRP, glue code, scaling, dead code, regressions).
2. **Assume you are never up to date:** Whenever a task involves crates, external protocols, tooling, algorithms, OS/terminal quirks, or ecosystem best practices, actively search the web as of the current date and ground decisions in verified, current sources rather than memory.
3. **Make it work, then make it right (for features):** Front-load clarity in the spec (pre-shooting reuse and cleanup), keep Pass 1 implementation clean and unblocked without agentic TDD ceremony, then harden integration via independent adversarial audit.
4. **Reproduce first (for bugs):** Every bug fix starts with a failing regression test at the real boundary before modifying production code.
5. **Human gates are mandatory:** Never code from an ambiguous spec, never post public GitHub comments without user approval, and never stage/commit/push/merge without explicit user instruction.

---

## Entry Flow Selection

Determine the flow before taking action:

- **Flow 1 — External Issue Triage:** Issue opened by an external user or colleague that has not yet been validated.
- **Flow 2 — Bug Fix:** Reproducible defect (internal or triaged external issue).
- **Flow 3 — Feature / Roadmap Delivery:** New capability, UX change, or architectural evolution.

---

## Flow 1 — External Issue Triage

Never jump straight into code on an unvetted external issue.

1. Read the full issue and comments (e.g., via `gh issue view <N> --comments` or your harness's GitHub integration), relevant source files, and `docs/roadmap.md`.
2. Challenge the request objectively:
   - Is it a usage question or already supported?
   - Is reproduction info, version, OS, terminal, or expected behavior missing?
   - Does it overlap with an existing roadmap item or open issue?
   - Is it out of scope or a no-go (and why)?
   - Or is it valid and actionable for Flow 2 (bug) or Flow 3 (feature)?
3. **Human Gate:** Present the factual assessment, recommended verdict/labels, and a concise drafted GitHub reply (if a response is warranted). Wait for the user's decision before commenting, closing, or starting work.

---

## Flow 2 — Bug Fix

1. **Branch:** Create `fix/<N>-<short-slug>` from an up-to-date `main` (or `fix/<short-slug>` if no issue exists).
2. **Reproduce first (Red):** Delegate to an Implementer subagent to write the smallest discriminating regression test at the real boundary (e.g., wire JSON fixture, TEA reducer transition, Ratatui render test, protocol loopback) and confirm it **fails** on the current code.
3. **Fix cleanly (Green):** Implementer fixes the root cause (not a symptom patch), confirms the regression test and all workspace gates pass (`prek run --all-files`, `cargo test --workspace --locked`, `cargo deny check`).
4. **Independent Integration Audit:** Delegate to an unprimed Auditor subagent to inspect the fix and surrounding callers/siblings for missed sites, coupled invariants, DRY/SRP issues, or regressions. Orchestrator loops targeted fixes with the Implementer until zero confirmed findings remain.
5. **Finalize:** Run the Synchronization & Delivery phase below.

---

## Flow 3 — Feature / Roadmap Delivery

### Phase 1 — Research, Spec & Pre-shot (Mandatory Human Gate)

Before writing production code:

1. **Research & Spike:** Inspect affected crates and contracts (`docs/architecture.md`, `docs/services/<svc>/{api,ux,protocol}.md`). Search the web for current crates, protocol specs, or ecosystem best practices whenever applicable (cite sources). Load `.agents/skills/tui-design/SKILL.md` for any UI/UX or interaction change. Run a small throwaway spike if technical feasibility is uncertain.
2. **Draft a concrete, actionable spec** covering:
   - **User Scenario (user-facing UX features only):** 1–3 sentences anchoring the user workflow before implementation details. Omit for refactors or internal/protocol work.
   - **Goal & Non-goals:** Exact observable behavior and explicit out-of-scope boundaries.
   - **Pre-shot Reuse & Cleanup:** Existing crates/helpers to reuse, code to rewrite or replace, and legacy glue/dead code to delete so the codebase stays lean.
   - **Vertical Slices:** Ordered, independently testable slices (each mapping cleanly to 1 atomic commit) with affected workspace layers (`core` → `services` → `apps`), data/state contracts, and edge cases.
   - **Acceptance Criteria & Verification:** Concrete tests and observable checks per slice.
3. **Challenge & Human Gate:** Surface trade-offs, open questions, and risks directly to the user. Wait for explicit approval of the spec before coding.
4. **Persist Spec, Issue & Branch:**
   - Persist the approved spec in the **GitHub Issue** (issue body or structured comment—never in a `docs/specs/` folder that rots in Git). If starting from the roadmap without an issue, open one first.
   - **ADRs (strictly forward-only, rare):** Never write retroactive ADRs. Only add a short `docs/adr/NNNN-short-slug.md` (~25 lines: `Status`, `Context`, `Decision`, `Alternatives rejected`, `Consequences`) when a **new** decision is (1) cross-cutting or costly to reverse, (2) had at least two credible alternatives, and (3) will matter in 6 months. Keep `docs/adr/README.md` as a 1-line-per-ADR index separating `Accepted` from `Superseded`. To replace a prior ADR, create the new ADR (`Supersedes: NNNN`) and update **only** the old ADR's `Status` line to `Superseded by [NNNN](...)`.
   - Create `feat/<N>-<short-slug>` from an up-to-date `main`.

### Phase 2 — Clean Implementation ("Make it work")

- Delegate slice-by-slice (or cohesive group) to an Implementer subagent with the approved spec and factual codebase pointers.
- No Pass 1 TDD ceremony: implement each vertical slice cleanly with solid unit/integration tests, keeping functions/files within `AGENTS.md` guardrails.
- Verify all automated gates pass (`prek run --all-files`, `cargo test --workspace --locked`, `cargo deny check`).

### Phase 3 — Independent Adversarial Integration Audit ("Make it right")

- Delegate to an unprimed Auditor subagent with factual context (approved spec, changed files, `git diff`).
- Auditor checks **whole-app integration**, not just the isolated diff: DRY across sibling modules/apps, SRP, leftover glue, crate/TEA layering, compile-time exhaustiveness, error handling, i18n parity, and scaling.
- Orchestrator triages findings, challenges the user on any architectural trade-off or scope split (e.g., deferring an unrelated cleanup to a dedicated follow-up issue), and loops fixes with the Implementer until clean.

---

## Synchronization & Delivery (Flows 2 & 3)

1. **Documentation & Skill Sync (Thoughtful, Not Mechanical):**
   - Synchronize `README.md`, `docs/` (`roadmap.md`, `architecture.md`, `docs/services/<svc>/*`), and—only when genuinely warranted—`AGENTS.md` or skills.
   - Both adding needed clarity and removing obsolete or dispersed details are equally valued: keep every document concise, accurate, and single-source without noise.
2. **Final Verification Gates:**
   - `prek run --all-files` (`cargo fmt`, `cargo clippy`, `cargo dry4rust`, `jscpd`)
   - `cargo test --workspace --locked`
   - `cargo deny check`
   - If `.dry4rust-baseline.json` changed, regenerate it cleanly via `cargo dry4rust baseline` (never hand-edit) and confirm zero test leaks and zero false negatives.
3. **Atomic Commits & Pull Request (on user go):**
   - Commit clean, testable vertical slices using Conventional Commits (`feat(...)`, `fix(...)`, `refactor(...)`, `docs(...)`).
   - Push the branch, open an English PR referencing `Closes #<N>`, watch CI to green, and deliver a concise final session report (what shipped, audit catches fixed, verification status, any follow-up issues).
