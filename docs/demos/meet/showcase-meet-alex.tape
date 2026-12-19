# Split-screen Left Pane (732x760): Alex in `acme-alice` (launched from `/meet @alice`) receiving Alice live over shared `kerm-meet-demo`.
# Recorded concurrently with `showcase-meet-alice.tape` against the same `KERM_MEET_WS_URL` (`--no-seed-peers`).

Source docs/demos/meet/_remotion-split.tape

Output video/public/captures/meet-split-alex.mp4

Hide
Type@5ms "& $env:KERM_MEET_BIN acme-alice --from-chat --subject '@alice' --nick 'Alex' --lang en --theme laurent --keymap default --log-file (Join-Path $env:KERM_MEET_CONFIG_DIR 'kerm-meet-alex.log')"
Enter
Sleep 2.2s
Type "v"
Sleep 1.3s
Show

# Live in 1-on-1 `acme-alice` with camera ON; wait calmly while Alice launches, joins `acme-alice`, and turns her camera ON.
Sleep 10.2s

# Raise hand (`[!]`, visible live in both panes) then reply in room chat
Type "h"
Sleep 1.2s
Tab
Sleep 400ms
Type "Welcome Alice! Live from the terminal."
Sleep 800ms
Enter
Sleep 3.5s

# Clean exit (trimmed out by Remotion's `trimAfter` during the final hold)
Ctrl+C
Sleep 200ms
