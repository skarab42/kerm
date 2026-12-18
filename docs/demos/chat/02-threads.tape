# Demo 02: Dedicated Threads inbox, thread detail pane, and live Pusher reply delivery.

Source docs/demos/chat/_base.tape

Output docs/demos/chat/out/02-threads.gif

Hide
Type "& $env:KERM_CHAT_BIN --lang en --theme charm --keymap default --log-file (Join-Path $env:KERM_CHAT_CONFIG_DIR 'kerm-chat.log')"
Enter
Sleep 2.5s
Show

Sleep 1s

# Open dedicated Threads view
Ctrl+T
Sleep 1.5s

# Open the 3-reply thread in the split detail pane
Enter
Sleep 1.5s

# Type and send a live reply (delivered via local Pusher v7 WebSocket)
Type "Shipped in v0.2! Zero flicker on wide tables too."
Sleep 500ms
Enter
Sleep 1.8s
Screenshot docs/demos/chat/out/02-threads.png
Sleep 1.2s

# Clean exit
Ctrl+C
Sleep 400ms
