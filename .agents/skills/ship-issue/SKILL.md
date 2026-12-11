---
name: ship-issue
description: Orchestrate end-to-end delivery for kerm issues and features across three separated roles (Orchestrator, Implementer, Independent Auditor) and three entry flows (External Triage, Bug Fix, Feature Delivery).
---

# Ship Issue & Feature Delivery

End-to-end delivery workflow for `kerm`. Strictly obeys `AGENTS.md` and composes with sibling skills (`code-audit`, `tui-design`) without duplicating their rules.

**Harness-agnostic:** Use whatever tools your harness provides for file access, terminal execution, web search, interactive user prompts, and subagent delegation. Never assume a specific agent runtime.

---

## Hard Rules (Non-Negotiable)

1. **Strict role separation — Orchestrator NEVER edits repository files:**
   - **Orchestrator (main agent):** Only orchestrates, frames factual context, enforces human gates, mediates Implementer ↔ Auditor loops, and writes the final summary. **NEVER** edits or creates repository files (code, tests, or docs) and **NEVER** self-audits.
   - **Implementer (delegated subagent):** Performs all repository edits (code, tests, docs) from the approved spec/repro or audit findings, and runs automated verification gates.
   - **Independent Auditor (delegated adversarial subagent, unprimed):** Runs `.agents/skills/code-audit/SKILL.md` in **Slice / diff review** mode (reporting directly to the Orchestrator; never mutating `docs/issues.md`), extended to affected callers, siblings, and whole-app integration—plus `.agents/skills/tui-design/SKILL.md` whenever UI/UX is touched.
2. **Fail-stop on delegation failure:** If a subagent fails, terminates, or cannot be relaunched cleanly, **STOP immediately and report the block to the user**. Never fall back to self-verification or direct edits.
3. **Exclusive Auditor verdict (`VERDICT: APPROVED` | `VERDICT: NEEDS_FIX`):**
   - **Only the Independent Auditor can approve.** Every audit MUST end with an explicit binary verdict: `VERDICT: APPROVED` or `VERDICT: NEEDS_FIX`.
   - On `VERDICT: NEEDS_FIX` (or after any follow-up refactor): send fixes to the Implementer, then spawn a **fresh** unprimed Independent Auditor. Repeat until a fresh Auditor returns `VERDICT: APPROVED`.
   - Never propose or perform commit, push, or PR without `VERDICT: APPROVED`.
4. **Zero bias to the Auditor:** Pass **only factual scope** (issue, approved spec/repro, changed file list, `git diff`). **NEVER** suggest suspected bugs, hints, or a directed checklist of files/issues to look for.
5. **Assume you are never up to date & enforce reuse/layering:** Search the web as of the current date for crates, protocols, algorithms, tooling, or OS/terminal quirks (cite sources). Both Implementer and Auditor MUST explicitly verify: no reinvented wheel (existing `kerm-core`/`kerm-tui` primitives or mature ecosystem crates), proper layer placement (`core` vs `services` vs `apps`), and shared helpers mutualized where appropriate.
6. **Human gates are mandatory:** Never code from an ambiguous spec, never post public GitHub comments without user approval, and never stage/commit/push/merge without explicit user instruction.

---

## Entry Flow Selection

- **Flow 1 — External Issue Triage:** Unvetted issue opened by an external user or colleague.
- **Flow 2 — Bug Fix:** Reproducible defect (internal or triaged external issue).
- **Flow 3 — Feature / Roadmap Delivery:** New capability, UX change, or architectural evolution.

---

## Flow 1 — External Issue Triage

Never jump straight into code on an unvetted external issue.

1. Read the full issue and comments (e.g., via `gh issue view <N> --comments` or your harness's GitHub integration), relevant source files, and `docs/roadmap.md`.
2. Challenge objectively: usage question or already supported? Missing repro/version/OS/terminal? Overlaps roadmap or another issue? Out of scope / no-go? Or valid for Flow 2 / Flow 3?
3. **Human Gate:** Present the factual assessment, recommended verdict/labels, and a concise drafted GitHub reply (if warranted). Wait for the user's decision before commenting, closing, or starting work.

---

## Flow 2 — Bug Fix

1. **Scope Escalation Check:** If fixing the bug introduces a new UI/UX component, a new wire/domain model, or spans multiple workspace layers (`core`/`services`/`apps`), run **Flow 3 Phase 1** (mini-Spec + Pre-shot reuse/layering + `tui-design` if UI + Human Gate) before Step 3 (still keeping the Red test in Step 2).
2. **Branch & Reproduce First (Red):** Create `fix/<N>-<short-slug>` from an up-to-date `main`. Delegate to an Implementer subagent to add the smallest discriminating regression test at the real boundary and confirm it **fails** before any production edit.
3. **Fix Cleanly (Green):** Implementer fixes the root cause (respecting `AGENTS.md` reuse, layering, and file/function guardrails) and passes all automated gates (`prek run --all-files`, `cargo test --workspace --locked`, `cargo deny check`).
4. **Independent Audit Loop:** Spawn an unprimed Independent Auditor (Hard Rules #3–#5) and loop with Implementer + fresh Auditor until `VERDICT: APPROVED`.
5. **Finalize:** Run Synchronization & Delivery below.

---

## Flow 3 — Feature / Roadmap Delivery ("Make it work, then make it right")

### Phase 1 — Research, Spec & Pre-shot (Mandatory Human Gate)

1. **Research & Spike:** Inspect affected crates and contracts (`docs/architecture.md`, `docs/services/<svc>/{api,ux,protocol}.md`). Search the web at the current date for crates, protocols, or best practices (cite sources). Load `.agents/skills/tui-design/SKILL.md` for any UI/UX change. Run a small throwaway spike if feasibility is uncertain.
2. **Draft an actionable spec** covering:
   - **User Scenario (user-facing UX features only):** 1–3 sentences anchoring the user workflow. Omit for refactors or internal/protocol work.
   - **Goal & Non-goals:** Exact observable behavior and explicit out-of-scope boundaries.
   - **Pre-shot Reuse, Layering & Cleanup:** Existing `kerm-core`/`kerm-tui` primitives or crates to reuse, target workspace layer for each new unit, code to rewrite/replace, and glue/dead code to delete.
   - **Vertical Slices:** Ordered, independently testable slices (each mapping cleanly to 1 atomic commit) with affected layers (`core` → `services` → `apps`), data/state contracts, and edge cases.
   - **Acceptance Criteria & Verification:** Concrete tests and observable checks per slice.
3. **Challenge & Human Gate:** Surface trade-offs, open questions, and risks directly to the user. Wait for explicit approval before coding.
4. **Persist Spec, Issue & Branch:**
   - Persist the approved spec in the **GitHub Issue** (body or structured comment—never in a `docs/specs/` folder in Git). Open an issue first if starting from the roadmap.
   - **ADRs (strictly forward-only, rare):** Never write retroactive ADRs. Only add a short `docs/adr/NNNN-short-slug.md` (~25 lines: `Status`, `Context`, `Decision`, `Alternatives rejected`, `Consequences`) when a **new** decision is (1) cross-cutting or costly to reverse, (2) had at least two credible alternatives, and (3) will matter in 6 months. Maintain `docs/adr/README.md` as a 1-line-per-ADR index separating `Accepted` from `Superseded`. To replace a prior ADR, create the new ADR (`Supersedes: NNNN`) and update **only** the old ADR's `Status` line to `Superseded by [NNNN](...)`.
   - Create `feat/<N>-<short-slug>` from an up-to-date `main`.

### Phase 2 — Clean Implementation ("Make it work")

- Delegate slice-by-slice (or cohesive group) to an Implementer subagent with the approved spec and factual codebase pointers.
- No Pass 1 TDD ceremony: implement cleanly with solid unit/integration tests within `AGENTS.md` guardrails, verifying reuse and correct layer placement.
- Pass all automated gates (`prek run --all-files`, `cargo test --workspace --locked`, `cargo deny check`).

### Phase 3 — Independent Adversarial Integration Audit ("Make it right")

- Spawn an unprimed Independent Auditor with **factual context only** (Hard Rules #3–#5).
- Auditor checks whole-app integration (DRY, SRP, reuse/no reinvented wheel, layer placement, glue, exhaustiveness, error handling, i18n parity, `tui-design` if UI, scaling) and returns `VERDICT: APPROVED` or `VERDICT: NEEDS_FIX`.
- On `VERDICT: NEEDS_FIX`: Orchestrator mediates fixes with the Implementer (escalating architectural trade-offs or scope splits to the user) and spawns a **fresh** Independent Auditor until `VERDICT: APPROVED`.

---

## Synchronization & Delivery (Flows 2 & 3)

1. **Documentation & Skill Sync (delegated to Implementer, verified by Auditor):**
   - Check every contract doc matching touched layers: `services/*` → `api.md` / `protocol.md`, `apps/*/ui` → `ux.md`, `core/*` → `architecture.md`, plus `README.md` and `roadmap.md` (and `AGENTS.md` / skills only when genuinely warranted).
   - Adding needed clarity and pruning obsolete/dispersed details are equally valued: keep every doc concise, accurate, and single-source.
2. **Final Verification Gates (must pass after the last edit, before `VERDICT: APPROVED`):**
   - `prek run --all-files` (`cargo fmt`, `cargo clippy`, `cargo dry4rust`, `jscpd`)
   - `cargo test --workspace --locked`
   - `cargo deny check`
   - If `.dry4rust-baseline.json` changed, regenerate cleanly via `cargo dry4rust baseline` (never hand-edit) and verify zero test leaks and zero false negatives.
3. **Atomic Commits & Pull Request (only after `VERDICT: APPROVED` and explicit user go):**
   - Commit clean, testable vertical slices using Conventional Commits (`feat(...)`, `fix(...)`, `refactor(...)`, `docs(...)`).
   - Push the branch, open an English PR referencing `Closes #<N>`, watch CI to green, and deliver a concise final session report (what shipped, audit catches fixed, verification status, any follow-up issues).
