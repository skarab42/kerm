# Demo 01: Workspace navigation, rich Markdown/tables, Quick Switcher, and unread/mention badges.

Source docs/demos/chat/_base.tape

Output docs/demos/chat/out/01-navigation.gif

Hide
Type "& $env:KERM_CHAT_BIN --lang en --theme charm --keymap default --log-file (Join-Path $env:KERM_CHAT_CONFIG_DIR 'kerm-chat.log')"
Enter
Sleep 2.5s
Show

# Pause on #general (welcome Markdown, reactions, wide table, permalink quote)
Sleep 2.5s

# Open Quick Switcher and jump to #dev (unread separator + Rust syntax-highlighted code)
Ctrl+K
Sleep 700ms
Type "dev"
Sleep 600ms
Enter
Sleep 2s
Screenshot docs/demos/chat/out/01-navigation.png
Sleep 1s

# Open Quick Switcher and switch to #ops (@alex mention + CI bot deployment card)
Ctrl+K
Sleep 600ms
Type "ops"
Sleep 600ms
Enter
Sleep 2.5s

# Clean exit
Ctrl+C
Sleep 400ms
