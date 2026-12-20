# Contributing to `kerm`

Thanks for your interest in contributing! Before opening a pull request, please read [AGENTS.md](AGENTS.md) for the workspace engineering standards and architectural guardrails.

## Development Setup

```powershell
# Install pre-commit, DRY gate, and test runner tools once (Node.js / npx is used for jscpd)
cargo install prek cargo-dry4rust cargo-nextest --locked

# Activate the Git pre-commit hook in this clone
prek install
```

Prebuilt `cargo-nextest` binaries are also available via [nexte.st](https://nexte.st/docs/installation/pre-built-binaries/) (or `nix develop` below).

On Linux, `kerm-meet` requires ALSA and `libclang` headers:

```bash
sudo apt-get install libasound2-dev libclang-dev pkg-config
```

Nix users can run `nix develop` for a preconfigured dev shell.

## Workflow & Conventions

1. **Coordinate first (pre-1.0):** before opening a PR, comment on the issue and wait to be assigned (or aligned on scope) so rapid pre-1.0 refactors do not collide. Uncoordinated PRs or PRs that do not follow [AGENTS.md](AGENTS.md) may be closed without review.
2. **Branch from `main`** using a short descriptive name (`feat/<topic>`, `fix/<topic>`, `refactor/<topic>`, `docs/<topic>`).
3. **Use [Conventional Commits](https://www.conventionalcommits.org/)** in your PR title and do not edit `CHANGELOG.md` by hand (PRs are squash-merged into `main`, and `release-plz` manages `CHANGELOG.md` and `v0.1.x` releases automatically from those titles):
   - `feat(chat): ...`, `fix(meet): ...`, `refactor(tui): ...`, `perf(meet): ...`, `docs: ...`, `chore(ci): ...`
4. **Run all verification gates locally before pushing:**
   ```powershell
   prek run --all-files
   cargo nextest run --workspace --locked
   cargo test --doc --workspace --locked
   cargo deny check
   ```
   - **Nix users:** `nix flake check` runs only the offline sandbox subset (`fmt`, `clippy`, `test`, and `cargo deny --offline check bans licenses sources`). It omits `cargo doc`, online `cargo deny` advisories, and the DRY checks (`cargo-dry4rust`, `jscpd`) — run `prek run --all-files` and `cargo deny check` outside the Nix sandbox (see [AGENTS.md](AGENTS.md) for the individual commands) to cover all remaining gates.
5. **Keep docs synchronized:** update and prune affected sections in `README.md` or `docs/` in the same PR.
6. **Never commit secrets:** never paste or commit `KERM_API_TOKEN`, `KERM_*_API_TOKEN`, `IK_API_TOKEN`, or `.env.agent`.

## Releases (Maintainers)

Releases are fully automated via [`release-plz`](release-plz.toml) + [`cargo-dist`](dist-workspace.toml) (`v0.1.x` tags, no rolling `canary`):

1. Merges into `main` automatically open/update a `chore(release): v0.1.x` PR bumping `[workspace.package].version` and `CHANGELOG.md`.
2. Merging that Release PR pushes tag `v0.1.x` (using the `RELEASE_PLZ_TOKEN` fine-grained PAT secret with `contents: write` + `pull-requests: write`), which triggers `cargo-dist` (`.github/workflows/release.yml`) to build Linux/macOS/Windows binaries, shell/PowerShell installers, and publish the GitHub Release.
3. If `dist-workspace.toml` changes, regenerate `.github/workflows/release.yml` with `dist generate` (verified in CI via `pr-run-mode = "plan"`).
