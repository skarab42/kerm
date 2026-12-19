# Test effectiveness and cost

Review both directions. List the material production promises, error boundaries, and consumers in scope (across `crates/core/*`, `crates/services/*`, `crates/ui/*`, and `crates/apps/*`), including ones with no tests. Then map each relevant test to the concrete regression it would detect. A green suite of individually sound tests can leave an entire promise unwitnessed.

1. **Test real transformations.** Trace a representative raw input (raw kChat JSON with PHP quirks, raw Pusher v7 double-encoded frame, raw `KeyEvent`/`Paste` into TEA `reduce`, or `TestBackend` render) through the public call and its real transformation. Identify the replaced boundary. A fixture that pre-normalizes input can hide a broken deserializer or missing `null_or_default` / `empty_array_or_map` guard.
2. **Verify independent assertions.** Read the expected value and the observable result. Ask what each would do if the target decision changed. A test that recomputes expected values with production logic or only checks `is_ok()` without verifying decoded fields, emitted `Effect`s, or rendered output can conceal a fault.
3. **Check cross-boundary wiring.** For example, verifying that `en.toml` and `fr.toml` have identical keys does not prove `rust_i18n::t!` actually resolves keys at runtime (both key parity and runtime resolution need witnesses). Similarly, testing `kerm-chat-rt` frame encoding does not prove `runtime.rs` delivers `WatchChannel` after `StartRealtime`.
4. **Keep tests fast and deterministic.** Ordinary `cargo test --workspace --locked` must never require live network access or `IK_API_TOKEN`. Before recommending test removal, list which observations survive all proposed removals together.

For a gap give the plausible fault, why the existing suite would miss it, user/caller consequence, and an independent expected observation.
