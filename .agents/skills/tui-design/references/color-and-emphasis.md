# Color and Emphasis Strategy

## Philosophy: Start Monochrome

The best TUIs start in monochrome and add color only where it earns its place. Color is a communication tool, not decoration. Every color choice should answer: "what does this color tell the user?"

---

## Color Palette Structure

### Recommended Palette (4-5 colors max)

| Role | Purpose | Example (Dark Terminal) |
|------|---------|------------------------|
| Base | Normal text, default state | Default foreground (#CCCCCC or white) |
| Muted | Secondary text, hints, labels | Dim/bright black (#666666) |
| Accent | Active focus, selection, primary actions | Cyan, blue, or green |
| Warning | Important, degraded state | Yellow or orange |
| Error | Destructive, failure, critical | Red |

### Extended Palette (6-8 colors, for data-heavy apps)

| Role | Purpose | Example |
|------|---------|---------|
| Base | Normal text | Default fg |
| Muted | Secondary info | Dim |
| Accent | Focus, selection | Cyan |
| Success | Positive state, healthy | Green |
| Warning | Caution, degraded | Yellow |
| Error | Failure, critical | Red |
| Info | Neutral highlight | Blue |
| Special | Brand, unique element | Magenta or custom |

---

## Where to Use Color

### Good Uses (color communicates meaning)

- **Status indicators** — green/yellow/red for healthy/warning/error
- **Active focus** — accent color on the focused element
- **Selected items** — accent or reverse video
- **Keybindings in hints** — accent color for the key, muted for description: `j/k` navigate
- **Errors and validation** — red for error text
- **Diff/change indicators** — green for added, red for removed
- **Category tags** — consistent colors per category

### Bad Uses (color is noise)

- Coloring every label differently
- Using bright/saturated color for entire blocks of text (hard to read)
- Saturated or garish background fills on large areas (reduces contrast — *neutral* tonal surface elevation is good; neon fills are not)
- More than 3-4 accent/semantic colors visible at once
- Color as the only indicator (not accessible to color-blind users)

### Surface Elevation Scale (Frameless Curated Themes)

For curated dark and light themes (OpenCode / Crush style), replace 4-sided borders with 3–4 calibrated neutral surface steps (avoid pure `#000000` and pure `#ffffff`):

| Token | Role | Dark Example | Light Example |
|-------|------|--------------|---------------|
| `surface_base` | Main reading canvas | `#0d0f14` | `#fafafa` |
| `surface_panel` | Sidebar, status strip, secondary panes | `#141720` | `#f1f3f7` |
| `surface_input` | Active composer / filter bar (with left `┃`) | `#181c27` | `#ebeff5` |
| `surface_elevated` | Floating modals, quick switcher, cards | `#1c202d` | `#ffffff` |

In **transparent (`Color::Reset`)** or **`NO_COLOR`** mode, omit painted surfaces and fall back to whitespace, left-accent bars (`┃`), and a minimal border on floating modals.

---

## Emphasis Techniques (When Color Isn't Enough)

### Weight

- **Bold** — Titles, selected items, key values, active states
- **Normal** — Body text, data values
- **Dim** — Hints, labels, timestamps, secondary info

### Contrast

- Reverse video for focused items — unambiguous, works in any terminal
- High contrast for important values
- Low contrast for ambient information

### Position

- Primary content gets the most prominent position
- Status indicators in consistent locations
- Key hints always in the same place (footer)

### Symbols and Icons

Use Unicode symbols to supplement color:

| Symbol | Meaning |
|--------|---------|
| `●` | Active, healthy, bullet |
| `○` | Inactive, empty |
| `▸` | Selected, current item |
| `✓` | Success, completed |
| `✗` | Failure, error |
| `⚠` | Warning |
| `…` | Truncated, more available |
| `▸▸` | Play, start |
| `■` | Stop, end |
| `◆` | Important, pinned |

---

## Terminal Compatibility

### Color Support Levels

1. **No color** — `NO_COLOR` env var **present and non-empty** (`no-color.org`) or `TERM=dumb`. Use emphasis only (bold, dim, reverse, symbols).
2. **16 colors** — Standard ANSI. Most compatible. Use named colors.
3. **256 colors** — Extended palette. Good balance of compatibility and options.
4. **Truecolor (24-bit)** — Modern terminals. Best appearance, least compatible.

### Strategy

- Detect terminal capability at startup
- Provide a `--no-color` flag and respect `NO_COLOR` environment variable
- Design for 16 colors first — treat 256/truecolor as enhancement
- Test your palette in both dark and light terminal themes
- Never rely on color alone — always pair with emphasis or symbols

### ANSI 16-Color Quick Reference (Dark Theme)

```
  Standard:
  30 Black    31 Red      32 Green    33 Yellow
  34 Blue     35 Magenta  36 Cyan     37 White

  Bright:
  90 Bright Black (Gray)   91 Bright Red
  92 Bright Green          93 Bright Yellow
  94 Bright Blue           95 Bright Magenta
  96 Bright Cyan           97 Bright White
```

### Recommended Mapping (Adaptive / Dark Terminal)

```
  Base:     Color::Reset (inherits terminal fg — never hardcode White/Black)
  Muted:    Bright Black (90) or semantic muted RGB (≥ 4.5:1 on intended bg)
  Accent:   Cyan (36) or semantic accent RGB (≥ 4.5:1 for text, ≥ 3:1 for borders)
  Success:  Green (32) or semantic green RGB
  Warning:  Yellow (33) or semantic amber/yellow RGB
  Error:    Red (31) or semantic red RGB
```

### WCAG 2.1 / 2.2 Contrast Thresholds

- **Normal text (primary & secondary):** **≥ 4.5:1** (WCAG AA); aim for **≥ 7.0:1** (AAA) on primary body text.
- **UI components, focus rules, badges, and dim tertiary hints:** **≥ 3.0:1** (never invisible on light terminals).
- **Verify mechanically:** Run `tui-pilot snapshot --json --bg dark` and `--bg light` (plus `kerm_app::theme::contrast::wcag_contrast_ratio` unit tests) to catch pastel-on-light contrast failures early.

---

## Dark vs Light Terminal Considerations

### Dark Terminal (most common)

- Default foreground is light text on dark background
- Muted text should be noticeably dimmer but still readable
- Accent colors can be saturated — they stand out against dark
- Avoid bright colors on bright background areas

### Light Terminal

- Default foreground is dark text on light background
- Dim text may be invisible — use different emphasis strategy
- Saturated colors may be harder to read — prefer darker tones
- Test your palette with inverted terminal theme

### Adapting

Best practice: support **Mode 2031** (`CSI ? 2031 h/l` → `CSI ? 997 ; 1|2 n`) for live terminal light/dark reporting where available, provide balanced dark and light presets (`--theme` / `/theme`), and use `Color::Reset` for base text. Always verify both dark and light backgrounds with `tui-pilot`.

---

## Styling by Component

### Header / Title

- Bold, base color. No special color needed — weight + position is enough.
- Optional: subtle accent underline or separator.

### Sidebar Navigation

- Active item: bold + accent color + indicator
- Inactive items: base color
- Section headers: muted, uppercase

### Data Table

- Header row: bold, muted color
- Data rows: base color
- Selected row: reverse video or accent background
- Sorted column header: accent underline

### Status Bar

- Reverse video or subtle background
- Status dot: colored by state (green/yellow/red)
- Key hints: accent for keys, muted for descriptions

### Modal

- Surface: `surface_elevated` + generous padding (`px=2, py=1`) + left-accent bar `┃` (thin rounded border only in transparent/`NO_COLOR` fallback)
- Title: bold
- Destructive action: red accent (`┃` tinted `theme.error`)
- Safe action: base or accent

### Form Inputs

- Label: base color, bold
- Input field: `surface_input` background + muted left bar `▎`
- Active input: `surface_input` + `theme.accent` heavy left bar `┃`
- Error text: red, below the field
- Placeholder: muted

### Toasts

- Success: green accent or symbol
- Error: red accent or symbol
- Warning: yellow accent or symbol
- Info: base or accent

---

## Anti-Patterns

- Rainbow status bars or headers
- Different colors for every table row
- Saturated or low-contrast background colors on panels (use calibrated neutral `surface_*` steps on curated themes, or `Color::Reset` in transparent mode)
- Red for non-error items (user will associate red with failure)
- More than 4 semantic/accent colors in any single screen
- Color as the sole differentiator between states (not accessible)
- Assuming the user's terminal background color without checking both dark and light modes
