# kerm Keybindings

Single source of truth for keyboard presets, named custom keymaps (`<config_dir>/kerm/keymaps/<name>.toml`), and action bindings across all `kerm` TUI applications (`kerm-chat`, `kerm-meet`, and shared modals/lists). See [ADR 0001](adr/0001-keymap-architecture-and-boundaries.md) and [ADR 0003](adr/0003-named-custom-keymaps.md) for the keymap architecture, named custom keymaps, and the boundary between configurable actions and inline text-editor primitives.

---

## 1. Selecting a Preset

`kerm` ships with three built-in keybinding presets:

| Preset | Description |
| --- | --- |
| `default` | Balanced bindings: arrow keys + Vim `h`/`j`/`k`/`l` navigation, `Ctrl+C` quit. |
| `vim` | Vim-first navigation (`Ctrl+U`/`Ctrl+D`, `Ctrl+B`, `g g`/`{`, `G`/`}`, `/` search, `g f` permalink, `z a` section fold, `Alt+j`/`Alt+k` channel switching). |
| `vscode` | IDE-style bindings (`Ctrl+P` quick switcher, `F2` edit, `Delete` delete, `Ctrl+Shift+C` copy, `Ctrl+Q` quit, `F1` help, no single-letter list navigation). |

You can switch keymaps (built-in presets or custom `.toml` keymaps) in three ways:

1. **CLI flag** *(overrides & persists to `config.toml`)*:
   ```sh
   kerm-chat --keymap vim
   kerm-meet my-room --nick Alice --keymap my-ergo
   ```
2. **Configuration file** (`<config_dir>/kerm/config.toml`):
   ```toml
   [tui]
   keymap = "vim" # "default" | "vim" | "vscode" | "<custom-name>"
   ```
3. **Interactive command** *(inside `kerm-chat` or `kerm-meet`)*:
   - `/keymap` opens the scrollable interactive picker listing built-in presets and custom keymaps (`Enter` applies & saves to `config.toml`, `Esc` cancels).
   - `/keymap <name>` switches to any built-in or custom keymap and persists immediately.

---

## 2. Custom Keymaps (`keymaps/<name>.toml`)

Named custom keymaps live in `<config_dir>/kerm/keymaps/<name>.toml`, shared across all `kerm` apps, while built-in presets (`default`, `vim`, `vscode`) stay pure:

- `/keymap new <name>` creates `<config_dir>/kerm/keymaps/<name>.toml` inheriting `base = "<preset>"` from the active keymap (cloning any active custom overrides uncommented, with all remaining actions documented and commented out with base defaults), activates it, and opens it in your OS editor.
- `/keymap edit [name]` opens an existing custom keymap in your OS editor (defaults to the active custom keymap; built-in presets cannot be edited directly).
- `/keymap update [name]` non-destructively appends newly introduced sections and commented action entries to an existing custom keymap without modifying your comments or overrides (refusing malformed TOML).
- `/keymap reload` reloads `<config_dir>/kerm/keymaps/*.toml` live without restarting the app.

Custom keymap names are lowercase single filenames and cannot shadow built-in presets (`default`, `vim`, `vscode`) or reserved subcommands (`new`, `edit`, `reload`, `update`).

---

## 3. 3-Layer Cascade & Syntax

Keybindings resolve in three layers (later layers override earlier ones):

1. **Built-in preset** (`default`, `vim`, or `vscode`).
2. **Suite-wide overrides** (`[common.global]`, `[common.nav]`, `[common.composer]`, `[common.modal]`) — automatically inherited by app panes and shared modals/pickers that map those common actions.
3. **App-specific overrides** (`[chat.*]`, `[meet.*]`) — override only that app's section without affecting other apps.

### Action → Keys Syntax

Each entry maps a `snake_case` action name to a single key sequence string or an array of key sequence strings (the first binding is displayed in help bars and modals):

- **Single key:** `jump_bottom = "}"`
- **Multiple bindings:** `jump_bottom = ["End", "G", "}"]`
- **Unbind an action:** `search_local = []`
- **Multi-key chords:** space-separated key inputs, e.g. `"g g"`, `"g f"`, `"z a"`. While a chord prefix is waiting for the next key, the status strip displays the pending prefix (e.g. `g …`); press `Esc` to cancel it.

### Conflict Eviction & Resilient Loading

- **Automatic conflict eviction:** Assigning a key sequence (or a prefix/extension of an existing chord) to an action automatically evicts the conflicting binding from any other action in the same table, so user overrides always win cleanly.
- **Resilient warnings:** Missing `keymaps/` directories return built-ins only. Malformed TOML, reserved/invalid filenames, unknown action names, or invalid key specs log a warning to the app's log file and fall back cleanly without crashing.

### Key Notation Guide

- **Modifiers:** `Ctrl+K`, `Shift+Enter`, `Alt+Up`, `Ctrl+Shift+C`, `Alt+Shift+7`, `Ctrl+Shift+1`, `Shift+Space`. `Shift` is preserved losslessly across letters, digits, symbols, and `Space` when combined with `Ctrl`, `Alt`, or `Super` (so `Alt+Shift+7` stays distinct from `Alt+7`, and `Ctrl+Shift+1` stays distinct from `Ctrl+1`). `Ctrl+<UPPER>` ASCII letters are normalized so `"Ctrl+C"` matches standard terminal events; `Alt+<UPPER>` (e.g. `Alt+K`) is equivalent to `Alt+Shift+<UPPER>` (`Alt+Shift+K`); `BackTab` is normalized to `Shift+Tab`; and canonical formatting orders modifiers as `Ctrl+Alt+Super+Shift+<Key>`. `kerm` progressively enables the Kitty Keyboard Protocol (`DISAMBIGUATE_ESCAPE_CODES`) on supporting terminals so `Shift+Enter` and modified shortcuts work without extra terminal configuration, while keeping `Alt+Enter` and `Ctrl+J` fallbacks on legacy terminals. On macOS, configure your terminal to send `Option` as `Meta`/`Esc+` for `Alt+*` shortcuts (or rebind them in a custom keymap).
- **Terminal & OS compatibility:** Some legacy terminals encode `Ctrl+/` as `Ctrl+_` (use `F1` or `?` in non-composer panes as built-in fallbacks), and some window managers or terminals intercept `Alt+Esc` (window cycling on Windows/KDE/GNOME) or `Ctrl+Shift+K` (terminal clear-scrollback). Any shortcut can be rebound via `/keymap new <name>`.
- **Named keys:** `Enter`, `Esc`, `Tab`, `Shift+Tab`, `Space`, `Backspace`, `Delete`, `Up`, `Down`, `Left`, `Right`, `Home`, `End`, `PageUp`, `PageDown`, `F1`–`F12`.
- **Characters:** Single printable characters like `"j"`, `"G"`, `"/"`, `"?"`, `"{"`, `"}"`.
- **Composer editing note:** Standard typing, cursor movement, selection, undo/redo, and word deletion (`Alt+Backspace`/`Ctrl+Backspace`, `Alt+Delete`/`Ctrl+Delete`) in text composers remain handled by `ratatui-textarea`.

---

## 4. Complete Preset Reference Tables

### Shared Suite (`[common.*]`)

#### `[common.global]`

| Action | `default` | `vim` | `vscode` | Description |
| --- | --- | --- | --- | --- |
| `quit` | `Ctrl+C` | `Ctrl+C` | `Ctrl+C`, `Ctrl+Q` | Exit the application cleanly |
| `focus_next` | `Tab` | `Tab` | `Tab` | Cycle focus to the next pane/control |
| `focus_prev` | `Shift+Tab` | `Shift+Tab` | `Shift+Tab` | Cycle focus to the previous pane/control |
| `dismiss` | `Esc` | `Esc` | `Esc` | Dismiss active modal, banner, or transient UI |
| `redraw` | `F5`, `Ctrl+L` | `F5`, `Ctrl+L` | `F5`, `Ctrl+L` | Clear and force a full terminal repaint |

#### `[common.nav]`

| Action | `default` | `vim` | `vscode` | Description |
| --- | --- | --- | --- | --- |
| `move_up` | `Up`, `k`, `Ctrl+P` | `k`, `Up`, `Ctrl+P` | `Up`, `Ctrl+P` | Move selection or scroll up one row |
| `move_down` | `Down`, `j`, `Ctrl+N` | `j`, `Down`, `Ctrl+N` | `Down`, `Ctrl+N` | Move selection or scroll down one row |
| `move_left` | `Left`, `h` | `h`, `Left` | `Left` | Move selection or focus left |
| `move_right` | `Right`, `l` | `l`, `Right` | `Right` | Move selection or focus right |
| `page_up` | `PageUp` | `PageUp`, `Ctrl+B` | `PageUp` | Scroll up by one viewport page |
| `page_down` | `PageDown` | `PageDown` | `PageDown` | Scroll down by one viewport page |
| `half_page_up` | *(unbound)* | `Ctrl+U` | *(unbound)* | Scroll up by half a viewport page |
| `half_page_down` | *(unbound)* | `Ctrl+D` | *(unbound)* | Scroll down by half a viewport page |
| `jump_top` | `Home` | `g g`, `{`, `Home` | `Home` | Jump to the first item or top of stream |
| `jump_bottom` | `End`, `G` | `G`, `}`, `End` | `End` | Jump to the last item or bottom of stream |
| `confirm` | `Enter` | `Enter` | `Enter` | Confirm highlighted selection |
| `cancel` | `Esc`, `q` | `Esc`, `q` | `Esc` | Cancel or close picker/modal |

#### `[common.composer]`

| Action | `default` | `vim` | `vscode` | Description |
| --- | --- | --- | --- | --- |
| `send` | `Enter` | `Enter` | `Enter` | Submit message, edit, or `/command` |
| `newline` | `Shift+Enter`, `Alt+Enter`, `Ctrl+J` | `Shift+Enter`, `Alt+Enter`, `Ctrl+J` | `Shift+Enter`, `Alt+Enter`, `Ctrl+J` | Insert a literal newline (`Ctrl+J` universal fallback) |
| `clear_input` | `Ctrl+U` | `Ctrl+U` | `Ctrl+U` | Clear composer buffer and reset history navigation |
| `history_prev` | `Up` | `Up` | `Up` | Recall previous prefix-filtered input history entry |
| `history_next` | `Down` | `Down` | `Down` | Recall next prefix-filtered input history entry |

#### `[common.modal]`

| Action | `default` | `vim` | `vscode` | Description |
| --- | --- | --- | --- | --- |
| `toggle` | `Space` | `Space` | `Space` | Toggle a checkbox, radio option, or onboarding save-token toggle |
| `test_notification` | `t`, `T` | `t`, `T` | `t`, `T` | Send a test notification from `/notify` |
| `confirm_yes` | `y`, `Y` | `y`, `Y` | `y`, `Y` | Confirm a yes/no dialog (e.g. delete or mark-all-read confirmation) |
| `confirm_no` | `n`, `N` | `n`, `N` | `n`, `N` | Decline/cancel a yes/no dialog |

---

### `kerm-chat` (`[chat.*]`)

#### `[chat.global]`

| Action | `default` | `vim` | `vscode` | Description |
| --- | --- | --- | --- | --- |
| `quick_switcher` | `Ctrl+K` | `Ctrl+K` | `Ctrl+P`, `Ctrl+K` | Open quick channel/DM/user switcher |
| `open_dm_picker` | `Ctrl+Shift+K` | `Ctrl+Shift+K` | `Ctrl+Shift+K` | Open Direct Message user picker modal |
| `search` | `Ctrl+F` | `Ctrl+F` | `Ctrl+F` | Open Search modal (`Messages`/`Files`/`Mentions`/`Saved`; `Alt+1..4` or `Tab` switches tabs, `Alt+←/→` filters files, `Ctrl+D` unsaves on `Saved`) |
| `open_mentions` | `Ctrl+Shift+M` | `Ctrl+Shift+M` | `Ctrl+Shift+M` | Open Search modal on the Recent Mentions tab (`/mentions`) |
| `open_threads` | `Ctrl+T` | `Ctrl+T` | `Ctrl+T` | Open the dedicated Threads view (`All` / `Unread`) |
| `open_drafts` | `Alt+d` | `Alt+d` | `Alt+d` | Open the dedicated Drafts & Scheduled view (`Drafts` / `Scheduled`) |
| `open_pinned` | `Alt+p` | `Alt+p` | `Alt+p` | Open the channel Pinned Posts modal (`/pins`, `/pinned`) |
| `toggle_channel_info` | `Ctrl+Alt+I`, `Alt+i` | `Ctrl+Alt+I`, `Alt+i` | `Ctrl+Alt+I`, `Alt+i` | Toggle the Channel Info & Members modal (`Info`/`Members`/`Files`; `/info`, `/members`) |
| `toggle_help` | `Ctrl+/`, `F1` | `Ctrl+/`, `F1` | `F1`, `Ctrl+/` | Toggle the keybindings & commands help modal |
| `prev_channel` | `Alt+Up` | `Alt+k`, `Alt+Up` | `Alt+Up` | Switch to previous channel in sidebar |
| `next_channel` | `Alt+Down` | `Alt+j`, `Alt+Down` | `Alt+Down` | Switch to next channel in sidebar |
| `prev_unread_channel` | `Alt+Shift+Up` | `Alt+Shift+K`, `Alt+Shift+Up` | `Alt+Shift+Up` | Switch to previous unread channel in sidebar |
| `next_unread_channel` | `Alt+Shift+Down` | `Alt+Shift+J`, `Alt+Shift+Down` | `Alt+Shift+Down` | Switch to next unread channel in sidebar |
| `toggle_unread_filter` | `Ctrl+Shift+U` | `Ctrl+Shift+U` | `Ctrl+Shift+U` | Toggle the unread-only sidebar channel filter |
| `mark_all_read` | `Alt+Esc` | `Alt+Esc` | `Alt+Esc` | Mark all unread channels and threads as read (with confirmation) |
| `focus_sidebar` | `Alt+1` | `Alt+1` | `Alt+1` | Directly focus the channel sidebar pane |
| `focus_messages` | `Alt+2` | `Alt+2` | `Alt+2` | Directly focus the messages pane (or Threads list / Drafts list / narrow thread messages) |
| `focus_composer` | `Alt+3` | `Alt+3` | `Alt+3` | Directly focus the main message composer (or narrow thread composer) |
| `focus_thread_messages` | `Alt+4` | `Alt+4` | `Alt+4` | Directly focus the open thread messages pane (no-op if no thread is open) |
| `focus_thread_composer` | `Alt+5` | `Alt+5` | `Alt+5` | Directly focus the open thread composer (no-op if no thread is open) |

#### Dedicated Threads View (`ThreadsList` pane)

Inherits `move_up`, `move_down`, `jump_top`, `jump_bottom` (automatically paginates older threads near the bottom), `move_left`/`move_right` (switch between `All` and `Unread` tabs), and `confirm` (open the selected thread in the detail pane without switching channels) from `[common.nav]` (plus `dismiss` from `[common.global]` to return to the active channel composer or close the open thread pane first), plus:

| Keys | Action |
| --- | --- |
| `o` | Open the selected thread in its parent channel |
| `m` | Toggle read/unread status on the selected thread |
| `a` | Mark all followed threads as read |
| `f` | Unfollow the selected thread |
| `K` | Copy the canonical kChat permalink URL of the selected thread's root post |
| `i` | Focus the open thread composer (or return to the active channel composer if no thread is open) |
| `?` | Open the keybindings & commands help modal |

#### Dedicated Drafts & Scheduled View (`DraftsList` pane)

Inherits `move_up`, `move_down`, `jump_top`, `jump_bottom`, `move_left`/`move_right` (switch between `Drafts` and `Scheduled` tabs), and `confirm` (on `Drafts`: open target channel/thread focusing composer; on `Scheduled`: edit scheduled message text in target composer) from `[common.nav]` (plus `dismiss` from `[common.global]` to return to the active channel composer), plus:

| Keys | Action |
| --- | --- |
| `e` | *(Scheduled tab)* Edit selected scheduled message text in target composer |
| `r` | *(Scheduled tab)* Open Schedule modal to reschedule selected message |
| `s` | *(Scheduled tab)* Send selected scheduled message immediately |
| `d` / `Delete` | Delete selected draft (or retry failed delete) / cancel selected scheduled message |
| `o` | Open draft (Drafts tab) or jump to target channel/thread (Scheduled tab) |
| `?` | Open the keybindings & commands help modal |

#### `[chat.sidebar]`

Inherits `move_up`, `move_down`, `move_left`, `move_right`, `jump_top`, `jump_bottom`, and `confirm` from `[common.nav]`, plus:

| Action | `default` | `vim` | `vscode` | Description |
| --- | --- | --- | --- | --- |
| `toggle_section` | `Space` | `Space`, `z a` | `Space` | Collapse/expand selected section header |
| `mute` | `m` | `m` | `m` | Toggle mute on selected channel, DM, or custom category |
| `channel_notifications` | `n` | `n` | `n` | Open per-channel notification preferences for selected channel |
| `favorite` | `f` | `f` | `f` | Toggle favorite status on selected channel |
| `move_channel` | `M` | `M` | `M` | Open "Move to…" category picker for selected channel |
| `reorder_category_up` | `Shift+Up` | `K`, `Shift+Up` | `Shift+Up` | Enter interactive Move/Reorder mode on selected category or channel and step up (`Enter` saves, `Esc` cancels) |
| `reorder_category_down` | `Shift+Down` | `J`, `Shift+Down` | `Shift+Down` | Enter interactive Move/Reorder mode on selected category or channel and step down (`Enter` saves, `Esc` cancels) |
| `create_category` | `c` | `c` | `c` | Create a new custom sidebar category |
| `rename_category` | `r` | `r` | `F2`, `r` | Rename selected custom sidebar category |
| `delete_category` | `d`, `Delete` | `d`, `Delete` | `Delete`, `d` | Delete selected custom sidebar category (with confirmation) |
| `sort_category` | `s` | `s` | `s` | Open sort mode picker (`Manual`/`Alphabetical`/`Recent`) for selected category |
| `mark_category_read` | `R` | `R` | `R` | Mark all unread channels in selected category/section as read (with confirmation) |
| `toggle_unreads_section` | `u` | `u` | `u` | Toggle the optional top `UNREADS` sidebar section |
| `close_conversation` | `x` | `x` | `x` | Hide/close the selected direct or group message from the sidebar |
| `open_actions` | `a` | `a` | `a` | Open the contextual Actions menu for the selected sidebar row |
| `search_local` | *(unbound)* | `/` | *(unbound)* | Open Search & Saved modal from sidebar |
| `focus_composer` | `i` | `i` | `i` | Jump directly to the active message composer |
| `open_help` | `?` | `?` | `?` | Open the keybindings & commands help modal |

#### `[chat.messages]` *(Main Stream & Thread Stream)*

Inherits `move_up`, `move_down`, `move_left`, `move_right`, `page_up`, `page_down`, `half_page_up`, `half_page_down`, `jump_top`, `jump_bottom`, and `confirm` (`Enter`: open thread in main stream, focus thread composer inside thread) from `[common.nav]`, plus:

| Action | `default` | `vim` | `vscode` | Description |
| --- | --- | --- | --- | --- |
| `scroll_left` | `Shift+Left`, `H` | `H`, `Shift+Left` | `Shift+Left` | Scroll wide tables & code blocks left in the selected message (or media preview) |
| `scroll_right` | `Shift+Right`, `L` | `L`, `Shift+Right` | `Shift+Right` | Scroll wide tables & code blocks right in the selected message (or media preview) |
| `open_thread` | `t` | `t` | `t` | Open thread for selected message (or close active thread) |
| `jump_permalink` | `g` | `g f` | `g` | Jump in-app to a same-workspace permalink embed (opens picker when 2+ exist) |
| `edit` | `e` | `e` | `F2`, `e` | Edit selected own message in the composer |
| `edit_history` | `E` | `E` | `E` | Open the Post Edit History modal for the selected edited message |
| `delete` | `d` | `d` | `Delete`, `d` | Delete selected own message (with confirmation modal) |
| `react` | `r` | `r` | `r` | Open filterable emoji reaction picker for selected message |
| `copy` | `y` | `y` | `Ctrl+Shift+C`, `y` | Copy selected message text (or attachment summary) to clipboard (OS clipboard locally with OSC 52 fallback; OSC 52 over SSH) |
| `bookmark` | `b` | `b` | `b` | Save/unsave (bookmark/flag) selected message |
| `pin_post` | `P` | `P` | `P` | Pin or unpin selected message in the active channel or open thread |
| `acknowledge_post` | `a` | `a` | `a` | Acknowledge or unacknowledge (within 5 min) the selected post (opens Acknowledgements modal on own post) |
| `view_acknowledgements` | `A` | `A` | `A` | Open the Acknowledgements detail modal for the selected post |
| `remind` | `m` | `m` | `m` | Open reminder picker for selected message |
| `forward_post` | `F` | `F` | `F` | Forward selected message to another channel or DM |
| `move_thread` | `W` | `W` | `W` | Move selected thread to another public or private channel |
| `mark_unread` | `U` | `U` | `U` | Mark active channel or open thread unread starting from selected message |
| `copy_permalink` | `K` | `K` | `K` | Copy canonical kChat permalink URL (`/pl/<uuid>`) of selected message |
| `copy_post_id` | `I` | `I` | `I` | Copy UUID of selected message to clipboard |
| `preview_media` | `v` | `v` | `v` | Preview attached media/text/OpenGraph or webhook image in-TUI (`←`/`→` gallery nav when 2+, or horizontal pan on single wide text/Markdown) |
| `open_media` | `o` | `o` | `o` | Open attached non-executable file or link in OS default app (opens picker when 2+ exist) |
| `save_media` | `s` | `s` | `s` | Save attached file to Downloads (opens picker when 2+ files exist) |
| `toggle_transcript` | `Space` | `Space` | `Space` | Expand or collapse a long voice message transcript |
| `search_local` | *(unbound)* | `/` | *(unbound)* | Open Search & Saved modal from message stream |
| `focus_composer` | `i` | `i` | `i` | Jump directly to the message composer (or thread composer inside a thread) |
| `open_help` | `?` | `?` | `?` | Open the keybindings & commands help modal |

#### `[chat.composer]` *(Main Composer & Thread Composer)*

Inherits all `[common.composer]` actions (`send`, `newline`, `clear_input`, `history_prev`, `history_next`), plus:

| Action | `default` | `vim` | `vscode` | Description |
| --- | --- | --- | --- | --- |
| `edit_last_post` | `Ctrl+E` | `Ctrl+E` | `Ctrl+E` | Edit your latest message in the active channel |
| `paste_attachment` | `Ctrl+V` | `Ctrl+V` | `Ctrl+V` | Paste an image from the OS clipboard as a queued attachment |
| `schedule_message` | `Alt+s` | `Alt+s` | `Alt+s` | Open the schedule time picker for the current composer message |
| `message_priority` | `Alt+m` | `Alt+m` | `Alt+m` | Open the message priority picker (`Standard`/`Important`/`Urgent`) in the main composer |
| `format_bold` | `Ctrl+B` | `Ctrl+B` | `Ctrl+B` | Format selection or cursor as bold (`**text**`) |
| `format_italic` | `Ctrl+I` | `Ctrl+I` | `Ctrl+I` | Format selection or cursor as italic (`*text*`) |
| `format_link` | `Ctrl+Alt+K` | `Ctrl+Alt+K` | `Ctrl+Alt+K` | Insert or wrap a Markdown link (`[text](url)`) |
| `format_code` | `Ctrl+Alt+C` | `Ctrl+Alt+C` | `Ctrl+Alt+C` | Format selection or cursor as inline or fenced code |
| `format_strikethrough` | `Alt+Shift+X` | `Alt+Shift+X` | `Alt+Shift+X` | Format selection or cursor as strikethrough (`~~text~~`) |
| `format_ordered_list` | `Alt+Shift+7` | `Alt+Shift+7` | `Alt+Shift+7` | Toggle ordered list prefix (`1. `, `2. `, …) |
| `format_unordered_list` | `Alt+Shift+8` | `Alt+Shift+8` | `Alt+Shift+8` | Toggle unordered list prefix (`- `) |
| `format_blockquote` | `Alt+Shift+9` | `Alt+Shift+9` | `Alt+Shift+9` | Toggle blockquote prefix (`> `) |
| `toggle_markdown_preview` | `Ctrl+Alt+P` | `Ctrl+Alt+P` | `Ctrl+Alt+P` | Toggle docked live Markdown preview above the active composer |

*(Inline completion in composers: `Tab` / `Shift+Tab` cycles `/command`, `@mention`, and `:emoji:` suggestions; `Right` at end of line accepts inline ghost text. Terminal compatibility: `Ctrl+I` is distinct from `Tab` on terminals supporting the Kitty Keyboard Protocol, whereas legacy terminals send `Tab`; any formatting or preview shortcut can be rebound via `/keymap new <name>`.)*

#### `[chat.modals]`

| Action | `default` | `vim` | `vscode` | Description |
| --- | --- | --- | --- | --- |
| `clear_custom_status` | `x`, `Delete` | `x`, `Delete` | `x`, `Delete` | Clear active custom status inside the status picker modal |
| `unsave_post` | `Ctrl+D` | `Ctrl+D` | `Ctrl+D` | Unsave (unbookmark) the highlighted post on the Search modal's Saved tab |

*(All `kerm-chat` modal footers and the sidebar Move/Reorder help bar dynamically display the active keymap's primary bindings for navigation, confirm, cancel, and modal-specific actions, omitting unbound actions.)*

---

### `kerm-meet` (`[meet.*]`)

#### `[meet.global]`

| Action | `default` | `vim` | `vscode` | Description |
| --- | --- | --- | --- | --- |
| `open_theme_picker` | `Ctrl+T` | `Ctrl+T` | `Ctrl+T` | Open interactive live-preview theme picker modal |

#### `[meet.lobby]`

| Action | `default` | `vim` | `vscode` | Description |
| --- | --- | --- | --- | --- |
| `random_room` | `Ctrl+N` | `Ctrl+N` | `Ctrl+N` | Generate a random room name and focus the room input field |

#### `[meet.controls]`

Inherits `move_up`, `move_down`, `page_up`, `page_down`, `half_page_up`, `half_page_down`, `jump_top`, and `jump_bottom` from `[common.nav]` (`move_left`/`move_right` are intentionally omitted so `h`/`l` stay dedicated to Raise Hand and Leave Room), plus:

| Action | `default` | `vim` | `vscode` | Description |
| --- | --- | --- | --- | --- |
| `toggle_mic` | `m` | `m` | `m` | Toggle local microphone mute |
| `toggle_camera` | `v` | `v` | `v` | Toggle local camera mute |
| `toggle_hand` | `h` | `h` | `h` | Toggle local raised-hand state |
| `toggle_video_stage` | `w` | `w` | `w` | Toggle remote video stage rendering |
| `next_speaker` | `n` | `n` | `n` | Pin next video speaker |
| `prev_speaker` | `p` | `p` | `p` | Pin previous video speaker |
| `open_audio_picker` | `a` | `a` | `a` | Open audio device picker modal |
| `open_camera_picker` | `c` | `c` | `c` | Open webcam device picker modal |
| `leave_room` | `l` | `l` | `l` | Leave active room and return to lobby |
| `open_help` | `?` | `?` | `F1`, `?` | Open scrollable `/help` modal |

#### `[meet.composer]`

Inherits all `[common.composer]` actions (`send`, `newline`, `clear_input`, `history_prev`, `history_next`) and can override any of them specifically for `kerm-meet`.

*(All `kerm-meet` modal footers — including `/audio` and `/camera` device pickers, `/help`, `/theme`, `/keymap`, `/notify`, and `/update` — dynamically display the active keymap's primary bindings, omitting unbound actions.)*

---

## 5. Complete Example Custom Keymap (`keymaps/my-vim.toml`)

Create with `/keymap new my-vim` (or place at `<config_dir>/kerm/keymaps/my-vim.toml`), then run `/keymap reload` to apply immediately:

```toml
# Layer 1: Base built-in preset ("default" | "vim" | "vscode", defaults to "default")
base = "vim"

# Layer 2: Suite-wide overrides (apply to kerm-chat, kerm-meet, and shared modals)
[common.global]
quit = ["Ctrl+C", "Ctrl+Q"]

[common.nav]
jump_top = ["g g", "Home"]
jump_bottom = ["G", "}", "End"]
half_page_up = "Ctrl+U"
half_page_down = "Ctrl+D"

[common.composer]
newline = ["Shift+Enter", "Alt+Enter", "Ctrl+J"]

# Layer 3: kerm-chat overrides
[chat.global]
quick_switcher = ["Ctrl+P", "Ctrl+K"]

[chat.sidebar]
toggle_section = ["Space", "z a"]

[chat.messages]
jump_permalink = "g f"
search_local = "/"

[chat.composer]
edit_last_post = "Ctrl+E"

# Layer 3: kerm-meet overrides
[meet.controls]
toggle_mic = ["m", "Space"]
open_help = ["F1", "?"]
```
