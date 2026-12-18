# Demo 03: Live-preview interactive `/theme` picker cycling through built-in palettes.

Source docs/demos/chat/_base.tape

Output docs/demos/chat/out/03-themes.gif

Hide
Type "& $env:KERM_CHAT_BIN --lang en --theme charm --keymap default --log-file (Join-Path $env:KERM_CHAT_CONFIG_DIR 'kerm-chat.log')"
Enter
Sleep 2.5s
Show

Sleep 1s

# Open interactive theme picker modal (starts on `charm`)
Type "/theme"
Sleep 500ms
Enter
Sleep 1.2s

# Live preview: charm -> tokyo -> laurent -> light -> tokyo
Down
Sleep 1.4s
Down
Sleep 1.4s
Down
Sleep 1.4s
Up
Sleep 700ms
Up
Sleep 1.2s
Screenshot docs/demos/chat/out/03-themes.png

# Apply `tokyo` theme
Enter
Sleep 2s

# Clean exit
Ctrl+C
Sleep 400ms
