# `kerm-chat` Roadmap (`KRM-01`)

Current state and prioritized remaining work for `kerm-chat`. Shared platform milestones (keybindings TOML, notifications, custom themes, OS keychain) are tracked in [`docs/roadmap.md`](../../roadmap.md).

---

## Shipped Today

- **Core TUI & Real-Time:** Workspace/channel sidebar with unread/mention badges, author-grouped Markdown stream, upward pagination (500-post buffer), Pusher v7 live sync + reconnect resync, read receipts, typing indicators, `Ctrl+K` Quick Switcher, and interactive onboarding.
- **Composer & Commands:** Multi-line composer, single-source-of-truth slash-command registry (`COMMAND_SPECS`), fuzzy autocomplete + inline ghost-text, prefix-filtered history persisted to disk, `/ws`, `/theme`, `/status` (presence + custom emoji/text status).
- **Messages & Threads:** Selection, edit (`e`/`Ctrl+E`), delete confirmation (`d`), filterable emoji reaction picker (`r`), adaptive Thread panel (`>= 110` cols split / `< 110` cols dedicated), upward thread pagination, `UNREAD THREADS` sidebar section, and collapsible sidebar sections.
- **Rich Media:** File uploads (drag & drop, `/attach` with `clipboard` + filesystem autocomplete, `Ctrl+V` PNG capture), open (`o`) & save (`s`), OpenGraph embed cards, workspace custom emojis, and centered in-TUI media preview (`v`, Halfblocks + Kitty/Sixel HD + animated GIFs + Markdown/text).

---

## Remaining Work (Prioritized)

### 1. Copy & Selection Ergonomics
- **Copy Message & Partial Selection (`#5`):** Add `y` (yank) on the selected message to copy its text to the clipboard (OSC 52 + native OS clipboard), document `Shift+drag` / `Option+drag` in `/help`, and add a `/mouse` toggle to temporarily suspend mouse capture for free terminal text selection.
- **Per-Channel Drafts:** Preserve unsent composer text when switching between channels or threads.
- **Focus-Aware Read Receipts:** Avoid marking incoming messages as read while the terminal window is unfocused (builds on `kerm-tui` focus tracking).

### 2. Sidebar Organization & Dedicated Threads View
- **Custom Sidebar Categories (`#4`):** Render user-defined kChat sidebar categories (`channels/categories`, `custom`) in user order as collapsible sections alongside Favorites, Channels, and Direct Messages.
- **Muted Channels Handling:** Detect muted channels (`notify_props.mark_unread == "mention"`), suppress unread badges (except `@mentions`), and group them in a collapsed-by-default `MUTED` section at the bottom of the sidebar (with optional `hide_muted = true` in `config.toml`, still reachable via `Ctrl+K` / `/join`).
- **Dedicated Threads View (All / Unread):** Add a top-level `↳ Threads` view (matching kChat's Collapsed Reply Threads view) with an `All / Unread` filter (`GET /api/v4/users/me/teams/:teamId/threads?extended=true[&unread=true]`) and side-by-side thread detail pane.

### 3. Rich Messages & Composer Polish
- **Internal kChat Permalink Previews (`#2`):** Detect same-workspace post links (`https://<subdomain>.kchat.infomaniak.com/.../pl/:postId`), lazily fetch & cache the referenced post (`GET /api/v4/posts/:postId`), and render a compact quoted preview card beneath the message.
- **Inline `@mention` & `:emoji:` Autocomplete:** Extend composer autocomplete beyond `/commands` to complete channel/workspace `@users` and `:emoji:` shortcodes (standard + custom).
- **Unread Separator Line:** Render a `─── New messages ───` divider at the last-read boundary when opening a channel with unread posts.

### 4. Discovery & Conversations
- **Global Search & Saved Posts:** Workspace message search (`POST /api/v4/teams/:teamId/posts/search`) with jump-to-channel, plus flagged/saved posts.
- **New DM & User Search:** User-search and direct-channel creation endpoints so `/msg <user>` can open conversations with users who do not yet have an existing DM.
- **`/meet` Bridge:** Launch or join a `kerm-meet` call directly from a channel or DM (paired with `kerm-meet` Lot 5).
