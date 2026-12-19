# Split-screen Left Pane (732x760): Alex in `acme-dev` (launched from chat) receiving Alice live over shared `kerm-meet-demo`.
# Recorded concurrently with `showcase-meet-alice.tape` against the same `KERM_MEET_WS_URL`.

Source docs/demos/meet/_remotion-split.tape

Output video/public/captures/meet-split-alex.mp4

Hide
Type@5ms "& $env:KERM_MEET_BIN acme-dev --from-chat --subject '#dev' --nick 'Alex' --lang en --theme laurent --keymap default --log-file (Join-Path $env:KERM_MEET_CONFIG_DIR 'kerm-meet-alex.log')"
Enter
Sleep 2.5s
Show

# Live in #dev with Bob & Charlie; around ~2.5s Alice joins live and around ~6.1s Alice's chat message arrives.
Sleep 6.8s

# Raise hand (visible live in both panes) then reply in room chat
Type "h"
Sleep 500ms
Tab
Sleep 250ms
Type "Welcome Alice! Live from the terminal."
Sleep 250ms
Enter
Sleep 3.5s

# Clean exit (trimmed out by Remotion's `trimAfter` during the final hold)
Ctrl+C
Sleep 200ms
