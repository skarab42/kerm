# `kerm` Brand & Visual Identity

`kerm` uses a modular **7×7 dot-matrix ("Glyph")** identity inspired by tactile hardware and modern dot-matrix displays (Nothing / Teenage Engineering), designed to translate 1:1 between vector SVGs (README, web) and pure Unicode terminal UIs.

---

## 1. Design System

- **Grid:** Every module icon lives on a strict **7×7 dot matrix** with a **subtle background dot grid** (`r=1.6` in SVG, muted `·` in TUI) and active circular dots (`r=3.6` in SVG, `●` in TUI).
- **Three visual states per dot:**
  - `0` — Inactive background grid dot (`#2E2E3D` dark / `#D6D6E2` light; `theme.divider` in TUI, `DIM` in `NO_COLOR`).
  - `1` — Primary structure dot (`#F4F4F7` dark / `#14141B` light; `theme.text` in TUI).
  - `2` — Signature accent dot (per-module accent in SVG; `theme.accent` in TUI, `BOLD` in `NO_COLOR`).
- **In-app headers stay minimal:** Inside active TUI views, apps keep their compact colored pill (` kerm-chat `, ` kerm-meet `). The 7×7 dot-matrix glyph is reserved for **onboarding / lobby cards**, **README**, and **web/showcase** contexts.

---

## 2. Module Registry & Accent Palette

| Code | App | Motif | Dark Accent | Light Accent | SVG Assets |
| :---: | --- | --- | :---: | :---: | --- |
| `KRM-00` | `kerm` *(suite)* | Geometric `K` | `#C084FC` | `#7E22CE` | `assets/brand/icons/kerm-{dark,light}.svg` |
| `KRM-01` | `kerm-chat` | Speech bubble + 3 typing dots | `#38BDF8` | `#0284C7` | `assets/brand/icons/chat-{dark,light}.svg` |
| `KRM-02` | `kerm-meet` | 3-bar voice waves | `#34D399` | `#059669` | `assets/brand/icons/meet-{dark,light}.svg` |
| `KRM-03` | `kerm-mail` | Envelope + V-flap | `#FB7185` | `#E11D48` | `assets/brand/icons/mail-{dark,light}.svg` |
| `KRM-04` | `kerm-drive` | Cloud folder | `#818CF8` | `#4F46E5` | `assets/brand/icons/drive-{dark,light}.svg` |
| `KRM-05` | `kerm-cal` | Calendar grid + active day | `#FBBF24` | `#D97706` | `assets/brand/icons/cal-{dark,light}.svg` |
| `KRM-06` | `kerm-contacts` | Directory silhouette | `#FB923C` | `#EA580C` | `assets/brand/icons/contacts-{dark,light}.svg` |
| `KRM-07` | `kerm-paste` | Clipboard snippet | `#F472B6` | `#DB2777` | `assets/brand/icons/paste-{dark,light}.svg` |
| `KRM-08` | `kerm-transfer` | Outbound transfer arrow | `#2DD4BF` | `#0D9488` | `assets/brand/icons/transfer-{dark,light}.svg` |
| `KRM-09` | `kerm-euria` | AI sparkle | `#A78BFA` | `#6D28D9` | `assets/brand/icons/euria-{dark,light}.svg` |

Hero lockups live at `assets/brand/kerm-hero-{dark,light}.svg`.

---

## 3. TUI Usage (`kerm-tui`)

All 10 matrices and serial codes are defined once in `kerm_app::BrandIcon` (`crates/core/kerm-app/src/brand.rs`, re-exported by `kerm_tui::BrandIcon`):

- `kerm_tui::split_brand_card(frame, area, BrandIcon::Chat, theme)` — splits a centered onboarding/lobby composition into a left 7×7 brand panel + clean whitespace gap and returns the right-hand form area (automatically collapsing to single-column on narrow terminals `< 68` columns).
- `kerm_tui::render_brand_card_header(frame, area, brand, title, theme)` — renders the shared 2-row brand header (` brand ` pill + bold title, followed by a subtle horizontal divider in transparent/`NO_COLOR` mode or clean breathing space on surface-enabled themes).
- `kerm_tui::render_brand_panel(frame, area, icon, theme)` — renders the 7×7 glyph + `KRM-XX` serial code.
- `kerm_tui::brand_glyph_lines(icon, theme)` — returns the raw 7 styled `Line<'static>` rows for custom layouts.
