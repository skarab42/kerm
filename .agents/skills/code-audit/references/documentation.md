# Documentation and public contracts

Pick an actual reader (a developer or coding agent) and a supported task. Follow their entry guide (`README.md`, `AGENTS.md`) through linked canonical references (`docs/roadmap.md`, `docs/architecture.md`, `docs/kchat-api.md`, `docs/ux-v0.1.md`) and the public Rust API, CLI flags, config precedence, or keybindings. Record prerequisites, defaults, expected effect, failure/recovery path, and how the reader verifies success.

Trace a disputed default through `clap` parsing, `ConfigStore` (`config.toml`, `.env`, `IK_API_TOKEN` precedence), and runtime invocation. Identify the effective owner when guides disagree. Check whether a statement governs the active milestone, describes a deferred M4 feature, or duplicates Git history.

For an omission, identify the step where the reader is blocked or misdirected (especially standalone API/Pusher contracts—`kirck` docs must never depend on external local repos). A short guide can be adequate when it links to a maintained canonical doc that supplies the prerequisite and verifiable result.

Report the reader-visible mismatch separately from any open decision about which promise to change. Find the canonical owner and its affected links, examples, and consumers. A concise spec that delegates exact crate versions, struct fields, theme colors, or translation strings to code/config (`Cargo.toml`, `theme.rs`, `locales/*.toml`) is sound—never flag omitted verbatim code/config as a documentation defect.
