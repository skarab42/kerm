# Showcase capture: 60fps frameless `kerm-chat` walkthrough (~15.4s) for Remotion `ChatScene`.
# Beats: #general -> Ctrl+K #dev -> Ctrl+T thread + live Pusher reply -> /theme live preview -> exit.

Source docs/demos/chat/_remotion.tape

Output video/public/captures/chat-showcase.mp4

Hide
Type "& $env:KERM_CHAT_BIN --lang en --theme charm --keymap default --log-file (Join-Path $env:KERM_CHAT_CONFIG_DIR 'kerm-chat.log')"
Enter
Sleep 2.5s
Show

# 1. #general (welcome Markdown, reactions, wide table, permalink quote)
Sleep 2.2s

# 2. Quick Switcher (Ctrl+K) -> #dev (unread separator + Rust/TOML code blocks)
Ctrl+K
Sleep 450ms
Type "dev"
Sleep 350ms
Enter
Sleep 2.2s

# 3. Dedicated Threads view (Ctrl+T) -> open thread + live Pusher reply
Ctrl+T
Sleep 900ms
Enter
Sleep 800ms
Type "Shipped in v0.2! Zero flicker."
Sleep 350ms
Enter
Sleep 1.5s

# 4. Return to #dev and cycle /theme live-preview modal (charm -> tokyo -> laurent -> tokyo)
Escape
Sleep 200ms
Escape
Sleep 300ms
Type "/theme"
Sleep 250ms
Enter
Sleep 600ms
Down
Sleep 800ms
Down
Sleep 800ms
Up
Sleep 600ms
Enter
Sleep 850ms

# 5. Clean exit
Ctrl+C
Sleep 200ms
