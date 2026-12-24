# Showcase capture: 1480x760 `kerm-chat` 6-beat walkthrough + live `/meet @alice` handoff into sibling `kerm-meet`.
# Beats: #general -> Ctrl+K #dev + live reaction -> Ctrl+T thread + live Pusher reply -> /search -> /theme (laurent) -> /meet @alice.

Source studio/tapes/_remotion.tape

Output studio/remotion/public/captures/chat-showcase.mp4

Hide
Type@5ms "function prompt { '' }; function kerm-chat { & $env:KERM_CHAT_BIN --lang en --theme charm --keymap default --log-file (Join-Path $env:KERM_CHAT_CONFIG_DIR 'kerm-chat.log') @args }; Clear-Host"
Enter
Sleep 500ms
Type@5ms "kerm-chat"
Enter
Sleep 2.5s
Show

# Beat 1: #general (sidebar, Markdown, reactions, wide GFM table, permalink card)
Sleep 3.2s

# Beat 2: Quick Switcher (Ctrl+K) -> #dev + live emoji reaction
Ctrl+K
Sleep 1.0s
Type "dev"
Sleep 1.0s
Enter
Sleep 1.8s
Shift+Tab
Sleep 300ms
Up
Sleep 400ms
Type "r"
Sleep 1.1s
Type "fire"
Sleep 1.0s
Enter
Sleep 1.6s

# Beat 3: Dedicated Threads view (Ctrl+T) -> expand 3-reply thread + live Pusher reply
Ctrl+T
Sleep 1.2s
Enter
Sleep 1.1s
Type "Shipped in v0.2! Zero flicker."
Sleep 900ms
Enter
Sleep 1.8s

# Beat 4: Return to #dev composer and run instant /search across seeded + live posts
Escape
Sleep 300ms
Escape
Sleep 400ms
Type "/search v0.2"
Sleep 900ms
Enter
Sleep 2.2s

# Beat 5: Live /theme preview (charm -> tokyo -> laurent) + apply laurent & clean hold
Escape
Sleep 400ms
Type "/theme"
Sleep 800ms
Enter
Sleep 1.0s
Down
Sleep 1.1s
Down
Sleep 1.1s
Enter
Sleep 1.6s

# Beat 6: Readable `/meet @alice` with @alice autocomplete -> launches full-screen `kerm-meet` (`acme-alice`)
Type "/meet @al"
Sleep 1.0s
Tab
Sleep 1.5s
Enter
Sleep 1.8s
Type "v"
Sleep 3.5s

# Clean exit: quit kerm-meet (resumes kerm-chat), then quit kerm-chat (trimmed out by Remotion)
Ctrl+C
Sleep 400ms
Ctrl+C
Sleep 200ms
