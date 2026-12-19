# `kerm-chat` Visual Documentation Demos

Reproducible, offline-recorded terminal demos of `kerm-chat` powered by [VHS](https://github.com/charmbracelet/vhs) and the deterministic local [`kerm-chat-demo`](../../../crates/apps/kerm-chat-demo) server (loopback kChat v4 REST + Pusher v7 WebSocket, zero external network or real credentials).

## Demos

### 1. Workspace Navigation & Rich Markdown

Showcases `#general` (Markdown, reactions, wide GFM table, permalink quote card), Quick Switcher (`Ctrl+K`), `#dev` (unread separator + syntax-highlighted Rust/TOML code blocks), and `#ops` (`@alex` mention + CI bot deployment card).

![kerm-chat navigation demo](out/01-navigation.gif)

### 2. Dedicated Threads Inbox & Live Replies

Opens the dedicated Threads view (`Ctrl+T`), expands the 3-reply thread in the split detail pane, and sends a live reply delivered over the local Pusher v7 WebSocket.

![kerm-chat threads demo](out/02-threads.gif)

### 3. Live-Preview Theme Picker

Runs `/theme` to cycle live through the built-in semantic palettes (`charm` → `tokyo` → `laurent` → `light` → `tokyo`) and applies `tokyo`.

![kerm-chat themes demo](out/03-themes.gif)

---

## Recording Locally

### Prerequisites

Install `vhs`, `ttyd`, and `ffmpeg` and ensure all three are available on `PATH`:

```powershell
# Windows (winget)
winget install Charmbracelet.VHS tsl0922.ttyd Gyan.FFmpeg
```

### Run the Pipeline

From the repository root:

```powershell
# Build `kerm-chat` + `kerm-chat-demo` and record all `[0-9]*.tape` docs demos (default: -Target docs)
pwsh -NoProfile -File docs/demos/chat/record.ps1

# Record 1480x760 H.264 MP4 Remotion showcase captures (`showcase-*.tape` -> `video/public/captures/`)
pwsh -NoProfile -File docs/demos/chat/record.ps1 -Target video

# Record both docs demos and Remotion showcase captures
pwsh -NoProfile -File docs/demos/chat/record.ps1 -Target all

# Re-record a single scenario without rebuilding binaries
pwsh -NoProfile -File docs/demos/chat/record.ps1 -Tape 02-threads -SkipBuild
pwsh -NoProfile -File docs/demos/chat/record.ps1 -Tape showcase-chat -SkipBuild

# Keep each tape's isolated temp config directory for debugging
pwsh -NoProfile -File docs/demos/chat/record.ps1 -Tape 01-navigation -SkipBuild -KeepConfig
```

For each tape, `record.ps1` spawns fresh deterministic loopback demo servers (`kerm-chat-demo` and/or `kerm-meet-demo`), creates isolated config directories, runs `vhs`, and tears down servers, temp directories, and environment variables cleanly in a `finally` block. Docs outputs are written to `docs/demos/chat/out/`, and Remotion showcase captures are written to the gitignored `video/public/captures/` directory:

- **`docs/demos/chat/showcase-chat.tape` → `video/public/captures/chat-showcase.mp4` (`1480×760`, `_remotion.tape`, uniform `65ms` typing):**
  1. `#general` — sidebar, Markdown, reactions, wide GFM table, and permalink card
  2. `Ctrl+K` Quick Switcher → `#dev` (Rust/TOML syntax highlighting + `New messages` separator) + live emoji reaction (`Shift+Tab`, `Up`, `r`, `fire`)
  3. Dedicated Threads (`Ctrl+T`) 45/55 split view + live Pusher v7 reply (`↳ 4 rep` in both panes)
  4. Instant `/search v0.2` across seeded and newly sent posts
  5. Live `/theme` preview (`charm` → `tokyo` → `laurent`), applying `laurent`
  6. Live `/meet @alice` handoff — pauses on `@alice` autocomplete, holds `> /meet @alice` in the composer (Remotion cuts cleanly at frame `1956` / `32.60s` strictly before `Enter`, and resumes `MeetScene` at frame `1992` / `33.20s` strictly after `kerm-meet` is rendered), spawning sibling `kerm-meet` directly into 1-on-1 room `acme-alice` (inheriting `laurent` + English locale from the shared temp `config.toml`) where Alex toggles his Halfblocks camera ON (`v`)
- **`docs/demos/meet/showcase-meet-alex.tape` + `showcase-meet-alice.tape` → `video/public/captures/meet-split-{alex,alice}.mp4` (`732×760` each, `_remotion-split.tape`, uniform `65ms` typing):**
  Recorded **concurrently** against a single shared `kerm-meet-demo --no-seed-peers` XMPP-over-WebSocket server: Alex is live in `acme-alice` (`--from-chat --subject "@alice"`, camera ON) on the left while Alice starts on a real shell (`alice@workstation ~ $`), runs `kerm-meet`, enters `acme-alice` from the standalone Lobby, toggles her camera ON (`v`) so both sides show distinct Halfblocks portraits, exchanges live room chat messages, and sees Alex's raised hand (`h`). Remotion trims the split-screen at `1056` frames (`17.60s`) strictly before either pane exits.

---

## Adding a New Feature Demo

1. Create `docs/demos/chat/NN-feature.tape` (numbered so `record.ps1` picks it up automatically).
2. Start the tape with `Source docs/demos/chat/_base.tape` and declare `Output docs/demos/chat/out/NN-feature.gif` (plus a keyframe `Screenshot docs/demos/chat/out/NN-feature.png` for visual review).
3. Launch `kerm-chat` inside a `Hide` … `Show` block so shell noise stays hidden:

   ```tape
   Source docs/demos/chat/_base.tape

   Output docs/demos/chat/out/04-my-feature.gif

   Hide
   Type "& $env:KERM_CHAT_BIN --lang en --theme charm --keymap default --log-file (Join-Path $env:KERM_CHAT_CONFIG_DIR 'kerm-chat.log')"
   Enter
   Sleep 2.5s
   Show
   ```

4. Keep each clip focused and concise (~8–15 seconds) and end cleanly with `Ctrl+C`.
5. Validate syntax with `vhs validate docs/demos/chat/NN-feature.tape`, record with `record.ps1 -Tape NN-feature`, and embed the resulting GIF in this file.
