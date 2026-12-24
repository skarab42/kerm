# `kerm` Studio — Visual Docs & Showcase Pipeline

Reproducible, offline-recorded terminal demos and the 1080p60 Remotion showcase for `kerm-chat` and `kerm-meet`.

All recordings run locally with zero external network calls or real credentials, powered by the deterministic loopback mock servers in [`tools/kerm-chat-mock`](../tools/kerm-chat-mock) (kChat v4 REST + Pusher v7 WebSocket) and [`tools/kerm-meet-mock`](../tools/kerm-meet-mock) (XMPP-over-WebSocket + Halfblocks portrait frames).

---

## Directory Layout

```text
studio/
├── tapes/
│   ├── _base.tape                  # Shared VHS preset for feature GIFs (1280×760, 30fps)
│   ├── _remotion.tape              # Shared VHS preset for 1480×760@60fps showcase captures
│   ├── _remotion-split.tape        # Shared VHS preset for 50/50 split-screen captures (732×760@60fps)
│   ├── chat/                       # Feature doc tapes -> studio/out/<name>.{gif,png}
│   │   ├── 01-navigation.tape      # Workspace navigation, Markdown, tables, Quick Switcher
│   │   ├── 02-threads.tape         # Dedicated Threads inbox & live Pusher reply
│   │   └── 03-themes.tape          # Interactive live-preview /theme picker
│   └── showcase/                   # Remotion showcase captures -> studio/remotion/public/captures/*.mp4
│       ├── chat.tape               # 6-beat kerm-chat walkthrough + live /meet @alice handoff
│       ├── meet-alex.tape          # Split-screen left pane (Alex in acme-alice)
│       └── meet-alice.tape         # Split-screen right pane (Alice from shell -> Lobby -> acme-alice)
├── assets/
│   └── portraits/                  # Mock Halfblocks camera portraits (alex.png, alice.png, bob.png)
├── remotion/                       # Remotion 1080p60 showcase video project
│   ├── public/captures/            # (gitignored) H.264 MP4 captures produced by showcase tapes
│   └── out/                        # (gitignored) Rendered showcase video (kerm-showcase.mp4)
├── out/                            # (gitignored) Generated feature GIFs and PNG keyframes
└── record.ps1                      # Recording runner (to be replaced by `cargo xtask studio`)
```

---

## Prerequisites

- **VHS recordings:** `vhs`, `ttyd`, and `ffmpeg` on `PATH`
  ```powershell
  # Windows (winget)
  winget install Charmbracelet.VHS tsl0922.ttyd Gyan.FFmpeg
  ```
- **Remotion showcase:** `pnpm` (and Node.js)

---

## Recording Tapes

From the repository root:

```powershell
# Build `kerm-chat` + `kerm-chat-mock` and record all feature doc tapes (`studio/tapes/chat/[0-9]*.tape`)
pwsh -NoProfile -File studio/record.ps1

# Record Remotion showcase MP4 captures (`studio/tapes/showcase/*.tape` -> `studio/remotion/public/captures/`)
pwsh -NoProfile -File studio/record.ps1 -Target video

# Record both feature doc tapes and Remotion showcase captures
pwsh -NoProfile -File studio/record.ps1 -Target all

# Re-record a single scenario without rebuilding binaries
pwsh -NoProfile -File studio/record.ps1 -Tape 02-threads -SkipBuild
pwsh -NoProfile -File studio/record.ps1 -Tape chat -SkipBuild
pwsh -NoProfile -File studio/record.ps1 -Tape meet-split -SkipBuild

# Keep each tape's isolated temp config directory for debugging
pwsh -NoProfile -File studio/record.ps1 -Tape 01-navigation -SkipBuild -KeepConfig
```

For each job, `record.ps1` spawns fresh loopback `kerm-chat-mock` and/or `kerm-meet-mock` processes, provisions isolated temporary config directories, executes `vhs` (running `meet-alex.tape` and `meet-alice.tape` concurrently against a single shared `kerm-meet-mock --no-seed-peers` server), and tears down processes, temp directories, and environment variables in a `finally` block.

---

## Rendering the Remotion Showcase

Once showcase captures exist in `studio/remotion/public/captures/`:

```powershell
# Install dependencies (first time)
pnpm --dir studio/remotion install

# Preview interactively in Remotion Studio
pnpm --dir studio/remotion run studio

# Render 1080p60 H.264 showcase to studio/remotion/out/kerm-showcase.mp4
pnpm --dir studio/remotion run render

# Render a single still frame
pnpm --dir studio/remotion run still

# Type-check Remotion sources
pnpm --dir studio/remotion exec tsc --noEmit
```

---

## Adding a New Feature Tape

1. Create `studio/tapes/chat/NN-feature.tape` (numbered so `record.ps1` picks it up automatically).
2. Source the shared base preset and point `Output` / `Screenshot` to `studio/out/`:

   ```tape
   Source studio/tapes/_base.tape

   Output studio/out/04-my-feature.gif

   Hide
   Type "& $env:KERM_CHAT_BIN --lang en --theme charm --keymap default --log-file (Join-Path $env:KERM_CHAT_CONFIG_DIR 'kerm-chat.log')"
   Enter
   Sleep 2.5s
   Show

   # ... interactions ...
   Screenshot studio/out/04-my-feature.png

   Ctrl+C
   Sleep 400ms
   ```

3. Keep each clip focused (~8–15 seconds) and end cleanly with `Ctrl+C`.
4. Validate syntax with `vhs validate studio/tapes/chat/NN-feature.tape` and record with `pwsh -NoProfile -File studio/record.ps1 -Tape 04-my-feature`.
