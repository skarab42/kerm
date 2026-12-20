# Documentation and public contracts

Pick an actual reader (a developer or coding agent) and a supported task. Follow their entry guide (`README.md`, `AGENTS.md`) through linked canonical references (`docs/README.md`, `docs/roadmap.md`, `docs/architecture.md`, `docs/keybindings.md`, `docs/services/<svc>/{api.md,ux.md}`, `docs/services/chat/{kchat-parity.md,headless-core.md}`, `docs/services/meet/protocol.md`) and the public Rust API, CLI flags, config precedence, or keybindings. Record prerequisites, defaults, expected effect, failure/recovery path, and how the reader verifies success, including parity badges (`kchat-parity.md`), module ownership (`headless-core.md`), and portal index entries (`docs/README.md`).

Trace a disputed default through `clap` parsing, `ConfigStore` (`config.toml`, `.env`, `KERM_<SVC>_API_TOKEN` / `KERM_API_TOKEN` / `IK_API_TOKEN` precedence), and runtime invocation. Identify the effective owner when guides disagree. Check whether a statement governs the active milestone, describes a deferred Wave P2/P3 feature, or duplicates Git history.

For an omission, identify the step where the reader is blocked or misdirected (especially standalone API/Pusher contracts—`kerm` docs must never depend on external local repos). A short guide can be adequate when it links to a maintained canonical doc that supplies the prerequisite and verifiable result.

Report the reader-visible mismatch separately from any open decision about which promise to change. Find the canonical owner and its affected links, examples, and consumers. A concise spec that delegates exact crate versions, struct fields, theme colors, or translation strings to code/config (`Cargo.toml`, `theme.rs`, `locales/*.toml`) is sound—never flag omitted verbatim code/config as a documentation defect.

**ADR immutability check (blocking):** Accepted ADRs (`docs/adr/NNNN-*.md`) are strictly immutable/forward-only per `AGENTS.md`. Flag any modification to the body of an accepted ADR (anything other than a `Status: Superseded by ...` transition) as a blocking `AGENTS.md` violation; architectural changes must be recorded in a new ADR instead.
