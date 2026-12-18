# ADR 0003: Named Custom Keymaps (`keymaps/<name>.toml`)

**Status:** Accepted (amends [ADR 0001](0001-keymap-architecture-and-boundaries.md))

## Context

A single shared `<config_dir>/kerm/keymap.toml` leaked user overrides onto built-in presets (`default`, `vim`, `vscode`), preventing clean preset switching. Users also lacked a discoverable catalog of all available actions and a safe way to receive newly introduced shortcuts across `kerm` upgrades.

## Decision

1. **Named Custom Keymap Profiles:** Replace `keymap.toml` with named files under `<config_dir>/kerm/keymaps/<name>.toml` loaded by `KeymapRegistry` (mirroring `themes/<name>.toml`), while keeping built-in presets (`default`, `vim`, `vscode`) pure and immutable.
2. **Base-Preset Inheritance & Full Commented Scaffolds:** Each custom file declares `base = "<default|vim|vscode>"` and `/keymap new <name>` scaffolds all `[common.*]` and app-specific actions commented out with their base defaults (emitting active overrides uncommented when cloning from a custom keymap).
3. **Non-Destructive `/keymap update [name]`:** Explicitly appends newly introduced sections and commented actions to existing custom files without modifying user comments or overrides, refusing malformed TOML.

## Alternatives Rejected

- **Single global override file (`keymap.toml`):** Rejected because overrides leaked across presets and broke clean switching to pure `vim` or `vscode`.
- **Full uncommented preset copy per custom file:** Rejected because copying every binding active would freeze bindings and mask new shortcuts added in future `kerm` releases.

## Consequences

- Built-in presets stay pure; users can maintain multiple named custom keymaps and switch cleanly via `/keymap`, `config.toml`, or `--keymap`.
- New shortcuts work automatically via `base` inheritance and can be surfaced in existing custom files via `/keymap update`.
