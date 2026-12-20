## Summary

<!-- Briefly describe what changed and why. -->

Closes #

## Checklist

- [ ] PR title follows [Conventional Commits](https://www.conventionalcommits.org/) (`feat(chat): ...`, `fix(meet): ...`, `refactor(tui): ...`, `docs: ...`)
- [ ] `prek run --all-files` passes (`cargo fmt`, `cargo clippy`, `cargo doc`, `cargo xtask check`, `cargo dry4rust`, `jscpd`)
- [ ] `cargo nextest run --workspace --locked` and `cargo test --doc --workspace --locked` pass
- [ ] `cargo deny check` passes
- [ ] Affected docs (`README.md`, `docs/`) are updated and pruned in the same PR
- [ ] No secrets, tokens, or personal fixtures included
