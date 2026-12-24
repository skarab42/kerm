# TUI Design Principles

## The Terminal as a Design Medium

The terminal is a constrained canvas: monospace characters, limited color, no smooth animations. These constraints are a feature, not a bug. They demand discipline. A well-designed TUI achieves elegance through restraint — every character, every space, every color choice must earn its place.

---

## 1. Visual Hierarchy

Visual hierarchy answers: what should the user look at first?

### Techniques

- **Position** — Top-left carries the most weight in LTR reading. Place primary content there.
- **Size** — Larger elements (wider tables, taller panels) feel more important.
- **Contrast** — Bright/colored text on dark background, or bold on regular. Use sparingly.
- **Isolation** — Important elements surrounded by whitespace draw the eye.
- **Grouping** — Related items grouped together; unrelated items separated by space or dividers.

### Hierarchy Levels

Every screen should have 3-4 clear levels:

1. **Primary** — The main content or data the user came for
2. **Secondary** — Supporting context, labels, metadata
3. **Tertiary** — Navigation hints, status, footer info
4. **Ambient** — Borders, decorative structure, separators

If everything looks the same level of importance, the hierarchy is flat and the user is overwhelmed.

---

## 2. Spacing

Spacing is the single most impactful design choice in a TUI.

### Rules of Thumb

- **Padding** — Minimum 1 cell of padding inside any bordered container. Prefer 2.
- **Gutters** — 2-4 cells between major panels. 1 cell between tightly related elements.
- **Margins** — Leave 1 cell margin at screen edges. Content should not touch the terminal border.
- **Sections** — 1 blank line between logical sections within a panel.

### Common Mistakes

- No padding inside borders — text touching borders looks cramped
- Inconsistent spacing between similar elements — destroys rhythm
- Maximizing content density at the expense of readability
- No breathing room between the UI and the terminal edge

### Spacing System

Define a spacing scale and stick to it:

| Token | Cells | Use |
|-------|-------|-----|
| xs | 1 | Tight element gaps |
| sm | 2 | Inter-element spacing |
| md | 4 | Panel gutters, section breaks |
| lg | 6 | Major section separation |
| xl | 8 | Screen-level margins |

---

## 3. Alignment

In a monospace grid, alignment is both easy and critical.

### Rules

- Left-align text content. Always. Right-align only for numbers in columns.
- Columnar data must align precisely — off-by-one alignment is visually jarring.
- Labels and values in key-value pairs should align on the colon/separator.
- Panel content should align across panels at the same vertical position when they share a row.

### Grid Alignment

Treat the terminal as a grid. Plan column positions:

```
Col  5   10   15   20   25   30   35   40   45   50
     |    |    |    |    |    |    |    |    |    |

     +----+----+--------------+---+----+----+---------+
     |         NAVIGATION     |      CONTENT          |
     +----+----+--------------+---+----+----+---------+
```

---

## 4. Frameless Surfaces, Left-Accent Bars & Minimal Dividers

Modern TUIs (OpenCode, Charm Crush, Claude Code) favor **frameless, surface-driven** layouts over 4-sided ASCII/Unicode boxes (`┌───┐` / `╭───╮`). Full-perimeter boxes add visual noise and eat 2 columns + 2 rows per container.

### Primary Separation Techniques (Prefer in Order)

1. **Whitespace & strict grid alignment** — The cleanest separator when zones already have distinct content rhythms.
2. **Tonal surface elevation** — Subtle neutral background steps (`surface_base` → `surface_panel` → `surface_elevated` → `surface_input`) paired with `px=2, py=1` padding let sidebars, composers, and floating modals float cleanly with **zero border lines**.
3. **Left-accent bars (`┃` or `▎`)** — A single 1-cell vertical stripe on the leading edge signals active composer focus, quoted messages, selected cards, or call banners without boxing all 4 sides.
4. **Hairline single dividers (`─` / `│`)** — Muted 1-cell dividers only where tonal contrast alone is insufficient (or in transparent `Color::Reset` mode).

### When a 4-Sided Border Is Still Justified

- Floating modals/overlays **only when running on a transparent (`Color::Reset`) or `NO_COLOR` theme** where no elevated surface background can separate the modal from the content behind it.
- Never nest boxes inside boxes, and never draw an outer frame around the entire terminal viewport (the terminal window is already the frame).

---

## 5. Typography in the Terminal

"Typography" in the terminal means: weight, style, emphasis.

### Techniques

- **Bold** — For titles, selected items, important values. Use intentionally.
- **Dim/Faint** — For secondary info, hints, disabled items.
- **Underline** — For links, interactive elements, current sort column.
- **Reverse video** — For focused/selected items, highlights.
- **Italic** — Rarely supported; avoid relying on it.

### Text Sizing

You can't change font size in the terminal. Use spacing and emphasis instead:

- A title with generous padding above and below feels "bigger."
- A bold line with dim surrounding lines stands out more than making everything bold.

---

## 6. Layout Composition

### Common Layout Patterns

**Sidebar + Content** — Navigation on the left, main view on the right. Classic, works for most apps.

```
+----------+----------------------------------+
| Sidebar  |  Content                         |
|          |                                  |
|          |                                  |
+----------+----------------------------------+
```

**Header + Body + Footer** — Title bar, main content, status bar. Good for focused tools.

```
+--------------------------------------------------+
| Header / Title Bar                               |
+--------------------------------------------------+
|                                                  |
|  Main Content                                    |
|                                                  |
+--------------------------------------------------+
| Status Bar                                       |
+--------------------------------------------------+
```

**Master-Detail** — List on the left, detail on the right. For browsing data.

```
+------------------+-------------------------------+
| List / Index     |  Detail View                  |
|                  |                               |
|                  |                               |
+------------------+-------------------------------+
```

**Dashboard Grid** — Multiple panels in a grid. For monitoring and overview.

```
+-------------------+-------------------+
| Panel A           | Panel B           |
+-------------------+-------------------+
| Panel C                               |
+---------------------------------------+
```

**Tabs + Content** — Tab bar at top, content below. For multi-mode tools.

```
+--------------------------------------------------+
| [Tab 1] [Tab 2] [Tab 3]                          |
+--------------------------------------------------+
|                                                  |
|  Content for active tab                          |
|                                                  |
+--------------------------------------------------+
```

### Choosing a Layout

- Single purpose, single workflow → Header + Body + Footer
- Navigation between features → Sidebar + Content
- Browse and inspect data → Master-Detail
- Monitor multiple data sources → Dashboard Grid
- Switch between modes/views → Tabs + Content

Many apps combine these: a sidebar with a header and footer, where the content area uses tabs or master-detail.

---

## 7. Responsive Terminal Design

Terminals resize. Your TUI must handle it.

### Strategies — "Shed, Don't Squish"

- **Shed secondary panels first** — Under narrow widths (`< 60` cols, or `80×24` when a thread/detail pane opens), hide or collapse the sidebar/rail rather than squeezing every column into unreadable 1-character stubs (`C…`).
- **Define minimum size** — Below a certain size, show a clear message instead of a broken UI.
- **Flexible panels** — Some panels have fixed width (sidebar), others take remaining space.
- **Progressive disclosure** — Show less detail at small sizes, more at large sizes (e.g. responsive keycap help bar dropping lowest-priority hints first).

### Breakpoints

| Category | Width | Strategy |
|----------|-------|----------|
| Tiny | < 40 cols | Show error message or minimal view |
| Narrow | 40-60 cols | Single column, no sidebar |
| Standard | 60-100 cols | Standard two-panel layout |
| Wide | 100-140 cols | Full dashboard with sidebars |
| Ultra-wide | > 140 cols | Extra panels or wider content |

---

## 8. Speed Is the UI

Perceived responsiveness is part of visual design (popularized by Yazi and modern Rust TUIs):

- **0% CPU at idle** — Event-driven loop (`EventStream` + `needs_redraw`), arming tick timers only when an animation is actively running.
- **Zero sync I/O on the render/input path** — Offload network, disk, and OS clipboard calls to async tasks / `spawn_blocking`.
- **Cache expensive layout work** — Memoize Markdown parsing, `syntect` syntax highlighting, and line wrapping keyed by content + viewport width.

---

## 9. Aesthetic Taste

### What Makes a TUI Look Premium

- Generous whitespace — the fastest upgrade from "looks like a debug tool" to "looks like a product"
- Consistent alignment — every element respects the grid
- Restrained color — a few colors used well, not every color available
- Clear focus — the user always knows where they are and what's active
- Thoughtful empty states — not just a blank screen
- Status bar with helpful hints — always visible, always useful

### What Makes a TUI Look Cheap

- Walls of text with no visual breaks
- Borders around every element
- Rainbow color usage
- Inconsistent spacing (2 cells here, 3 there, 1 elsewhere)
- No visual distinction between what's clickable and what's not
- Missing or invisible focus indicators
- Error messages that dump raw errors into the UI
