# Split-screen Right Pane (732x760): Alice starting in standalone `kerm-meet` Lobby, joining `acme-dev` live with Alex.
# Recorded concurrently with `showcase-meet-alex.tape` against the same `KERM_MEET_WS_URL`.

Source docs/demos/meet/_remotion-split.tape

Output video/public/captures/meet-split-alice.mp4

Hide
Type@5ms "& $env:KERM_MEET_BIN --nick 'Alice' --lang en --theme charm --keymap default --log-file (Join-Path $env:KERM_MEET_CONFIG_DIR 'kerm-meet-alice.log')"
Enter
Sleep 2.5s
Show

# Standalone Lobby hold (~1.6s) before typing room slug `acme-dev`
Sleep 1.6s
Type "acme-dev"
Sleep 400ms
Enter
Sleep 1.4s

# Focus room chat composer and send a live message to Alex
Tab
Sleep 250ms
Type "Hey Alex! Crystal clear from the CLI."
Sleep 250ms
Enter

# Hold while receiving Alex's raised hand + live reply
Sleep 6.8s

# Clean exit (trimmed out by Remotion's `trimAfter` during the final hold)
Ctrl+C
Sleep 200ms
