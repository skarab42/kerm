# Split-screen Right Pane (732x760): Alice starting on a real shell (`alice@workstation ~ $`), launching `kerm-meet`, and joining `acme-alice` live with Alex.
# Recorded concurrently with `showcase-meet-alex.tape` against the same `KERM_MEET_WS_URL` (`--no-seed-peers`).

Source docs/demos/meet/_remotion-split.tape

Output video/public/captures/meet-split-alice.mp4

Hide
Type@5ms "function prompt { 'alice@workstation ~ $ ' }; function kerm-meet { & $env:KERM_MEET_BIN --nick 'Alice' --lang en --theme charm --keymap default --log-file (Join-Path $env:KERM_MEET_CONFIG_DIR 'kerm-meet-alice.log') @args }; Clear-Host"
Enter
Sleep 3.5s
Show

# Real shell prompt hold (~0.8s) before calmly launching `kerm-meet`
Sleep 800ms
Type@65ms "kerm-meet"
Sleep 350ms
Enter

# Standalone Lobby hold (~1.4s) before typing matching room slug `acme-alice`
Sleep 1.4s
Type@65ms "acme-alice"
Sleep 450ms
Enter

# Joined 1-on-1 room (`PARTICIPANTS (2): Alex, Alice`) — Alex's animated portrait is live while Alice's camera is OFF
Sleep 1.6s

# Turn Alice's camera ON (`v`) -> Alex's left pane immediately lights up with Alice's animated portrait
Type "v"
Sleep 1.4s

# Focus room chat composer and send a live message to Alex
Tab
Sleep 250ms
Type "Hey Alex! Crystal clear from the CLI."
Sleep 300ms
Enter

# Hold while receiving Alex's raised hand (`[!]`) + live reply
Sleep 7.4s

# Clean exit (trimmed out by Remotion's `trimAfter` during the final hold)
Ctrl+C
Sleep 200ms
