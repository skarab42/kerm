# Security and privacy

Use defensive source inspection and nonsensitive artifacts. Record categories, locations, and intended recipients. Keep secret values (`IK_API_TOKEN`, `IK_AGENT_API_TOKEN`, Pusher channel auth signatures) and live credentials out of the review and out of Git.

1. **Credentials & secret egress.** Trace `IK_API_TOKEN`, `IK_AGENT_API_TOKEN`, and `BroadcastAuth` (`auth`, `shared_secret`) from entry (env var, `.env`, `<config_dir>/.env`, onboarding input) through `BearerToken`, `reqwest` sensitive headers, `Debug`/`Display` impls, error messages, and `tracing` logs. Verify secrets are redacted in every sink, never echoed in CLI args/history, and written with restrictive permissions (`0600` on Unix) when persisted.
2. **Host & URL trust boundaries.** Trace subdomain and path inputs through `Subdomain`, `HostResolver`, and `build_pusher_url`. Verify RFC 1035 DNS label enforcement, reserved-prefix rejection (`api`, `broadcasting`), path-traversal rejection, and TLS-only (`https://` / `wss://`) transport without arbitrary host redirection.
3. **Untrusted remote content in a terminal.** Chat messages, usernames, channel topics, filenames, and server error bodies come from remote users/servers. Trace how raw strings flow into `tui-markdown`, `emojis`, and Ratatui widgets—check for terminal escape-sequence injection (ANSI/OSC control chars in untrusted strings), unbounded allocations on huge payloads, and panic-free parsing on malformed JSON or PHP/Laravel quirks.
4. **Supply-chain & dependency hygiene.** Check `deny.toml`, `.cargo/config.toml` (`global-min-publish-age = "7 days"`), and any `CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE=allow` overrides to ensure only justified, audited crates enter `Cargo.lock`.

Report the effective protection or gap from these artifacts, the affected sink or boundary, and the exact missing guarantee where a conclusion remains open.
