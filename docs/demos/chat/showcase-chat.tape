# Showcase capture: 1480x760 `kerm-chat` 6-beat walkthrough + live `/meet @alice` handoff into sibling `kerm-meet`.
# Beats: #general -> Ctrl+K #dev + live reaction -> Ctrl+T thread + live Pusher reply -> /search -> /theme (laurent) -> /meet @alice.

Source docs/demos/chat/_remotion.tape

Output video/public/captures/chat-showcase.mp4

Hide
Type "& $env:KERM_CHAT_BIN --lang en --theme charm --keymap default --log-file (Join-Path $env:KERM_CHAT_CONFIG_DIR 'kerm-chat.log')"
Enter
Sleep 2.5s
Show

# Beat 1 (~3.2s): #general (sidebar, Markdown, reactions, wide GFM table, permalink card)
Sleep 3.2s

# Beat 2 (~4.3s): Quick Switcher (Ctrl+K) -> #dev + live emoji reaction
Ctrl+K
Sleep 450ms
Type "dev"
Sleep 450ms
Enter
Sleep 1.1s
Shift+Tab
Sleep 150ms
Up
Sleep 250ms
Type "r"
Sleep 450ms
Type "fire"
Sleep 350ms
Enter
Sleep 800ms

# Beat 3 (~4.5s): Dedicated Threads view (Ctrl+T) -> expand 3-reply thread + live Pusher reply
Ctrl+T
Sleep 950ms
Enter
Sleep 650ms
Type "Shipped in v0.2! Zero flicker."
Sleep 350ms
Enter
Sleep 1.25s

# Beat 4 (~3.1s): Return to #dev composer and run instant /search across seeded + live posts
Escape
Sleep 200ms
Escape
Sleep 250ms
Type "/search v0.2"
Sleep 250ms
Enter
Sleep 1.85s

# Beat 5 (~4.5s): Live /theme preview (charm -> tokyo -> laurent) + apply laurent & clean hold
Escape
Sleep 250ms
Type "/theme"
Sleep 250ms
Enter
Sleep 700ms
Down
Sleep 950ms
Down
Sleep 950ms
Enter
Sleep 1.5s

# Beat 6 (~7.2s): Readable `/meet @alice` with @alice autocomplete -> launches full-screen `kerm-meet` (`acme-alice`)
Type@65ms "/meet @al"
Sleep 650ms
Tab
Sleep 1.3s
Enter
Sleep 1.6s
Type "v"
Sleep 2.6s

# Clean exit: quit kerm-meet (resumes kerm-chat), then quit kerm-chat (trimmed out by Remotion)
Ctrl+C
Sleep 400ms
Ctrl+C
Sleep 200ms
