# Ratatui (Rust) — Framework Guide

## Overview

Ratatui is a Rust TUI framework built on immediate-mode rendering. It gives maximum control and performance. Termina (`ratatui-termina`) handles the terminal backend.

**Best for:** High-performance tools, long-running monitors, system utilities where Rust is already the language.

---

## Architecture

Ratatui is immediate-mode: you describe what to render each frame, and the framework diffs it to the terminal.

```
App State → handle_events() → update state → draw(state, frame) → diff → terminal
```

- **App State** — Struct holding all application state
- **handle_events** — Reads termina events, maps to actions
- **update** — Applies action to state (pure logic)
- **draw** — Renders state to frame (pure rendering)
- **Terminal** — Ratatui handles efficient diffing to the actual terminal

---

## Project Structure (Recommended)

```
myapp/
├── src/
│   ├── main.rs          // Entry point, terminal setup, event loop
│   ├── app.rs           // App state, update logic
│   ├── event.rs         // Event handling, async event reader
│   ├── ui.rs            // Top-level draw function
│   ├── screens.rs       // Screen module declarations (no mod.rs; clippy::mod_module_files = "deny")
│   ├── screens/
│   │   ├── dashboard.rs // Dashboard screen rendering + state
│   │   ├── records.rs   // Records screen
│   │   └── settings.rs  // Settings screen
│   ├── components.rs    // Component module declarations
│   ├── components/
│   │   ├── table.rs     // Reusable table component
│   │   ├── sidebar.rs   // Navigation sidebar
│   │   ├── input.rs     // Text input component
│   │   └── statusbar.rs // Status bar
│   ├── theme.rs         // Colors, styles, spacing constants
│   ├── keybind.rs       // Keybinding definitions
│   ├── domain.rs        // Domain module declarations
│   └── domain/
│       ├── models.rs    // Domain types
│       └── service.rs   // Data access, async operations
├── Cargo.toml
└── README.md
```

---

## Event Loop & Terminal Lifecycle (Ratatui 0.30 + `kerm-tui`)

In `kerm`, never hand-roll raw-mode setup/teardown or `poll(100ms)` loops. Use `kerm_tui::TerminalSession` (built on Ratatui 0.30's `try_init()` / `restore()`, with a UI-thread-scoped panic hook, `CSI ? 2026 h/l` synchronized frames, `CSI ? 1004` focus events, `CSI ? 2004` bracketed paste, and Unix `?1000h ?1006h` mouse capture without `?1003h` any-motion spam):

```rust
// Runtime sketch (see crates/ui/kerm-tui/src/terminal.rs and crates/apps/kerm-chat/src/runtime.rs)
use kerm_tui::event::{Event, EventStream, KeyEventKind};
use futures_util::StreamExt;
use kerm_tui::TerminalSession;

async fn run_tui(mut session: TerminalSession, mut state: AppState) -> color_eyre::Result<()> {
    let mut events = EventStream::new();
    let mut needs_redraw = true;

    loop {
        if needs_redraw {
            session.draw_synchronized(|frame| ui::draw(frame, &state))?;
            needs_redraw = false;
        }

        // 0% CPU idle: only arm a tick timer when an animation/spinner actually needs it
        let tick = async {
            if state.needs_tick() {
                tokio::time::sleep(std::time::Duration::from_millis(120)).await;
            } else {
                std::future::pending::<()>().await;
            }
        };

        tokio::select! {
            maybe_ev = events.next() => match maybe_ev {
                Some(Ok(Event::Key(key))) if matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) => {
                    // Normalize Windows AltGr (CONTROL | ALT on Char) before dispatch
                    needs_redraw |= state.handle_key(key);
                }
                Some(Ok(Event::Resize(w, h))) => {
                    state.resize(w, h);
                    needs_redraw = true;
                }
                Some(Ok(Event::FocusLost)) => {
                    state.clear_transient_mouse_state();
                    needs_redraw = true;
                }
                Some(Err(err)) => return Err(err.into()),
                None => break,
                _ => {}
            },
            () = tick => {
                state.advance_tick();
                needs_redraw = true;
            }
        }

        if state.should_quit {
            break;
        }
    }
    Ok(())
}
```

### Strict Teardown Order (Post-Mortem Rule)

Always disable terminal modes **before** leaving alternate screen and disabling raw mode—otherwise buffered mouse/focus sequences (`[<...`) leak into the user's shell prompt:

1. Reset progress/title (`OSC 9;4;0`, `OSC 0`), pop Kitty keyboard flags (if enabled)
2. Disable mouse (`?1006l ?1000l`), focus (`?1004l`), bracketed paste (`?2004l`)
3. `cursor::Show` (`draw()` hides the cursor every frame)
4. `LeaveAlternateScreen` → `disable_raw_mode()`

Also coalesce mouse wheel bursts per frame (e.g., cap at 6 steps/frame as in `kerm_tui::terminal::events`) so trackpad inertia never causes scroll lag.

---

## App State and Actions

```rust
// app.rs
use kerm_tui::event::KeyEvent;

pub struct App {
    pub should_quit: bool,
    pub current_screen: Screen,
    pub width: u16,
    pub height: u16,
    pub records: Vec<Record>,
    pub records_state: LoadingState<Vec<Record>>,
    pub selected_record: usize,
    pub sidebar_selected: usize,
}

pub enum Screen {
    Dashboard,
    Records,
    Settings,
}

pub enum LoadingState<T> {
    Idle,
    Loading,
    Loaded(T),
    Error(String),
}

impl App {
    pub fn new() -> Self {
        Self {
            should_quit: false,
            current_screen: Screen::Dashboard,
            width: 0,
            height: 0,
            records: Vec::new(),
            records_state: LoadingState::Idle,
            selected_record: 0,
            sidebar_selected: 0,
        }
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> &Self {
        match self.current_screen {
            Screen::Dashboard => self.handle_dashboard_key(key),
            Screen::Records => self.handle_records_key(key),
            Screen::Settings => self.handle_settings_key(key),
        }
        self
    }

    pub fn should_quit(&self) -> bool {
        self.should_quit
    }

    pub fn resize(&mut self, width: u16, height: u16) {
        self.width = width;
        self.height = height;
    }
}
```

---

## Theme and Styling

Never hardcode `Color::White` or `Color::DarkGray` for base text, and never reconstruct `Theme` on every frame. Store a resolved `kerm_tui::Theme` in app state (built via `Theme::resolve(preset, Theme::env_no_color())` with `Color::Reset` for adaptive base text) and pass `&Theme` into `draw(...)`:

```rust
// Semantic tokens (see crates/ui/kerm-tui/src/theme.rs)
// - theme.text: Color::Reset (adapts to dark/light terminal background)
// - theme.text_muted: secondary metadata (WCAG AA >= 4.5:1 on intended bg)
// - theme.accent / theme.accent_secondary: focus rules, keycaps, active signals
// - theme.error / theme.status_*: semantic state indicators (paired with symbols)

// Spacing constants
pub const PADDING_XS: u16 = 1;
pub const PADDING_SM: u16 = 2;
pub const PADDING_MD: u16 = 4;
pub const SIDEBAR_WIDTH: u16 = 22;
pub const STATUS_BAR_HEIGHT: u16 = 1;
pub const HEADER_HEIGHT: u16 = 1;
pub const MIN_WIDTH: u16 = 50;
pub const MIN_HEIGHT: u16 = 20;
```

---

## Drawing (Rendering)

```rust
// ui.rs
use ratatui::prelude::*;
use crate::app::App;
use crate::theme::Theme;

pub fn draw(f: &mut Frame, app: &App, theme: &Theme) {
    // Handle minimum size
    if app.width < MIN_WIDTH || app.height < MIN_HEIGHT {
        let msg = format!(
            "Terminal too small ({}x{}). Minimum: {}x{}",
            app.width, app.height, MIN_WIDTH, MIN_HEIGHT
        );
        let paragraph = Paragraph::new(msg)
            .style(theme.error)
            .alignment(Alignment::Center);
        f.render_widget(paragraph, f.area());
        return;
    }

    // Layout: header + content + status bar
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(HEADER_HEIGHT),
            Constraint::Min(0),       // Content
            Constraint::Length(STATUS_BAR_HEIGHT),
        ])
        .split(f.area());

    draw_header(f, chunks[0], app, theme);
    draw_content(f, chunks[1], app, theme);
    draw_status_bar(f, chunks[2], app, theme);
}

fn draw_content(f: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(SIDEBAR_WIDTH),
            Constraint::Min(0),
        ])
        .split(area);

    draw_sidebar(f, columns[0], app, theme);
    draw_main_panel(f, columns[1], app, theme);
}

fn draw_sidebar(f: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let block = Block::default()
        .borders(Borders::RIGHT)
        .border_style(theme.border)
        .padding(Padding::new(PADDING_SM, PADDING_SM, PADDING_XS, PADDING_XS));

    let items = vec!["Dashboard", "Records", "Logs", "Settings"];
    let list = List::new(items.iter().enumerate().map(|(i, item)| {
        let style = if i == app.sidebar_selected {
            theme.highlight
        } else {
            theme.base
        };
        ListItem::new(Line::from(format!(
            "{} {}",
            if i == app.sidebar_selected { "▸" } else { " " },
            item
        )))
        .style(style)
    }))
    .block(block);

    f.render_widget(list, area);
}

fn draw_status_bar(f: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let status = Span::styled(" ● Connected", theme.success);
    let spacer = Span::raw("  ");
    let hints = Span::styled(
        " j/k: navigate  Enter: select  ?: help  q: quit",
        theme.muted,
    );

    let line = Line::from(vec![status, spacer, hints]);
    let paragraph = Paragraph::new(line).style(theme.muted);

    f.render_widget(paragraph, area);
}
```

---

## Async Events

Never call blocking `EventReader::poll(...)` with a non-zero timeout inside an `async fn`—it stalls the Tokio worker thread and burns CPU at idle. Always use `kerm_tui::event::EventStream` (`termina` with `event-stream`) multiplexed with `tokio::select!` against app/network channels, and offload blocking work (e.g., OS clipboard, file I/O) to `tokio::task::spawn_blocking`.

---

## Component Pattern

```rust
// components/table.rs
use ratatui::prelude::*;

pub struct TableState {
    pub selected: usize,
    pub scroll_offset: usize,
}

pub fn draw_data_table<'a>(
    f: &mut Frame,
    area: Rect,
    columns: &[(&str, u16)],
    rows: &[Vec<Span<'a>>],
    state: &mut TableState,
    theme: &Theme,
) {
    let header = Row::new(
        columns.iter().map(|(name, _)| {
            Cell::from(*name).style(theme.header)
        }),
    )
    .bottom_margin(1);

    let data_rows: Vec<Row> = rows
        .iter()
        .enumerate()
        .map(|(i, cells)| {
            let style = if i == state.selected {
                theme.highlight
            } else {
                theme.base
            };
            Row::new(cells.iter().map(|c| Cell::from(c.clone()))).style(style)
        })
        .collect();

    let widths: Vec<Constraint> = columns
        .iter()
        .map(|(_, w)| Constraint::Length(*w))
        .collect();

    let table = ratatui::widgets::Table::new(data_rows, &widths)
        .header(header)
        .block(Block::default().padding(Padding::horizontal(1)));

    let mut table_state = ratatui::widgets::TableState::default();
    table_state.select(Some(state.selected));
    f.render_stateful_widget(table, area, &mut table_state);
}
```

---

## Keybindings

```rust
// keybind.rs
use kerm_tui::event::{KeyCode, KeyEvent, Modifiers};

pub enum Action {
    Up,
    Down,
    Enter,
    Back,
    Quit,
    Search,
    Help,
    Refresh,
    NextPanel,
    PrevPanel,
}

impl Action {
    pub fn from_key(key: KeyEvent) -> Option<Self> {
        match (key.modifiers, key.code) {
            (KeyModifiers::NONE, KeyCode::Char('j')) | (KeyModifiers::NONE, KeyCode::Down) => Some(Action::Down),
            (KeyModifiers::NONE, KeyCode::Char('k')) | (KeyModifiers::NONE, KeyCode::Up) => Some(Action::Up),
            (KeyModifiers::NONE, KeyCode::Enter) => Some(Action::Enter),
            (KeyModifiers::NONE, KeyCode::Esc) => Some(Action::Back),
            (KeyModifiers::NONE, KeyCode::Char('q')) => Some(Action::Quit),
            (KeyModifiers::CONTROL, KeyCode::Char('c')) => Some(Action::Quit),
            (KeyModifiers::NONE, KeyCode::Char('/')) => Some(Action::Search),
            (KeyModifiers::NONE, KeyCode::Char('?')) => Some(Action::Help),
            (KeyModifiers::NONE, KeyCode::Char('r')) => Some(Action::Refresh),
            (KeyModifiers::NONE, KeyCode::Tab) => Some(Action::NextPanel),
            (KeyModifiers::SHIFT, KeyCode::BackTab) => Some(Action::PrevPanel),
            _ => None,
        }
    }
}
```

---

## Best Practices

1. **Always restore terminal state** — In a `Drop` guard plus a panic hook (idempotent — both may run): leave the alternate screen, `Show` the cursor (`draw()` hides it every frame), `disable_raw_mode`, disable mouse/paste if enabled.
2. **Use `Layout` and constraints** — `Constraint::Min(0)` for flexible areas, `Constraint::Length(n)` for fixed
3. **Keep draw functions pure** — They should only read state and produce output
4. **Use `Block` for padding and borders** — Don't add spaces manually
5. **Handle resize** — Listen for `Event::Resize` and update stored dimensions
6. **Use `Padding` struct** — Consistent padding via `Block::padding(Padding::new(...))`
7. **Test update logic** — Since state updates are pure functions, they're straightforward to test
8. **Use `Line` and `Span` for styled text** — Compose styled text declaratively

---

## Common Mistakes

- Not restoring terminal state on panic (use a `Drop` guard)
- Computing layout in the event handler instead of the draw function
- Hardcoding dimensions instead of using `f.area()` and `Layout`
- Not using the `Table` widget's stateful rendering for selection
- Blocking the event loop with sync I/O (use channels + async tasks)
- Forgetting that `Layout::split` borrows the area — clone if needed

---

## Dependencies

In `kerm`, always declare minimal explicit features in workspace `Cargo.toml` (never `tokio --features full`):

- **Core TUI**: `ratatui` 0.30 (`termina` backend), `termina` 0.3 (`features = ["event-stream"]`), `kerm-tui`.
- **Async**: `tokio` with explicit features only (`fs`, `macros`, `net`, `rt`, `rt-multi-thread`, `sync`, `time`).
- **Optional**: `ratatui-textarea`, `tui-markdown`, `unicode-segmentation`, `unicode-width`.
- **Dev / Gates**: `cargo fmt`, `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`, `cargo xtask check`, `cargo nextest run --workspace --locked`, `cargo deny check`.

## Unicode Notes

- Ratatui measures width via `unicode-width`; `Line`/`Span` handle it internally. Use `kerm_tui::text::{truncate_to_width, sanitize_terminal_text, sanitize_multiline_text}`—never hand-roll truncation or render unsanitized remote text.
- No BiDi/RTL shaping in Ratatui: text renders in logical order — see `references/unicode-and-text.md`.

## Testing Notes

- **Deterministic unit/layout tests**: `ratatui::backend::TestBackend` renders to an in-memory buffer with no TTY — always include `80×24` regression tests for new screens and modals.
- **Live PTY visual & WCAG inspection**: use `tui-pilot` (`cargo build -p xtask --features tui-pilot --bin tui-pilot`) to drive the real binary, capture PNG screenshots, test live resizes, and audit WCAG 2.1 contrast ratios across dark and light backgrounds — see `references/live-inspection.md`.
