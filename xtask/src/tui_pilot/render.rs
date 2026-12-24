//! Crisp PNG rasterizer for `vt100::Screen` using `swash` + geometric box-drawing.

use std::{
    fs,
    path::{Path, PathBuf},
};

use swash::{
    FontRef,
    scale::{Render, ScaleContext, Source},
    zeno::Format,
};
use vt100::{Cell, Screen};

use super::{
    contrast::{Rgb, ThemeBg, default_bg, resolve_cell_colors},
    png::write_rgb_png,
};

const CELL_W: usize = 9;
const CELL_H: usize = 18;
const PADDING: usize = 12;
const FONT_SIZE: f32 = 14.0;
const BASELINE_Y: i32 = 14;

/// Pixel rectangle on the raster canvas.
#[derive(Clone, Copy)]
struct Rect {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

impl Rect {
    const fn new(x: usize, y: usize, w: usize, h: usize) -> Self {
        Self { x, y, w, h }
    }
}

/// Minimal RGB24 pixel canvas.
struct Canvas {
    width: usize,
    height: usize,
    rgb: Vec<u8>,
}

impl Canvas {
    fn new(width: usize, height: usize, bg: Rgb) -> Self {
        let mut rgb = vec![0u8; width * height * 3];
        for px in rgb.as_chunks_mut::<3>().0 {
            *px = bg;
        }
        Self { width, height, rgb }
    }

    fn set_pixel(&mut self, x: usize, y: usize, color: Rgb) {
        if x < self.width && y < self.height {
            let idx = (y * self.width + x) * 3;
            self.rgb[idx..idx + 3].copy_from_slice(&color);
        }
    }

    fn blend_pixel(&mut self, x: usize, y: usize, color: Rgb, alpha: u8) {
        if x >= self.width || y >= self.height || alpha == 0 {
            return;
        }
        let idx = (y * self.width + x) * 3;
        if alpha == 255 {
            self.rgb[idx..idx + 3].copy_from_slice(&color);
            return;
        }
        let a = u16::from(alpha);
        let inv = 255 - a;
        for c in 0..3 {
            let dst = u16::from(self.rgb[idx + c]);
            let src = u16::from(color[c]);
            let mixed = (src * a + dst * inv + 127) / 255;
            if let Ok(byte) = u8::try_from(mixed) {
                self.rgb[idx + c] = byte;
            }
        }
    }

    fn fill_rect(&mut self, rect: Rect, color: Rgb) {
        let x_end = (rect.x + rect.w).min(self.width);
        let y_end = (rect.y + rect.h).min(self.height);
        for y in rect.y..y_end {
            for x in rect.x..x_end {
                self.set_pixel(x, y, color);
            }
        }
    }
}

/// Loaded system monospace font bytes (regular, optional bold, and optional symbol fallback).
struct LoadedFonts {
    regular: Option<Vec<u8>>,
    bold: Option<Vec<u8>>,
    symbol: Option<Vec<u8>>,
}

/// Render `screen` to an RGB24 pixel buffer and write it as a PNG file to `out`.
pub(crate) fn render_screen_png(screen: &Screen, theme: ThemeBg, out: &Path) -> Result<(), String> {
    let (width, height, rgb) = rasterize_screen(screen, theme)?;
    write_rgb_png(out, width, height, &rgb)
}

/// Rasterize `screen` into `(width, height, rgb24_bytes)`.
pub(crate) fn rasterize_screen(
    screen: &Screen,
    theme: ThemeBg,
) -> Result<(u32, u32, Vec<u8>), String> {
    let (rows, cols) = screen.size();
    let width = usize::from(cols.get()) * CELL_W + PADDING * 2;
    let height = usize::from(rows.get()) * CELL_H + PADDING * 2;
    let mut canvas = Canvas::new(width, height, default_bg(theme));
    let fonts = load_system_fonts();
    let mut scale_ctx = ScaleContext::new();

    for row in 0..rows.get() {
        for col in 0..cols.get() {
            let Some(cell) = screen.cell(row, col) else {
                continue;
            };
            if cell.is_wide_continuation() {
                continue;
            }
            draw_cell(&mut canvas, &fonts, &mut scale_ctx, cell, row, col, theme);
        }
    }

    draw_cursor(&mut canvas, screen, theme);

    let w_u32 = u32::try_from(width).map_err(|_| "image width overflow".to_owned())?;
    let h_u32 = u32::try_from(height).map_err(|_| "image height overflow".to_owned())?;
    Ok((w_u32, h_u32, canvas.rgb))
}

#[expect(
    clippy::too_many_arguments,
    reason = "cell draw coordinates, canvas, font context, and theme are cohesive render inputs"
)]
fn draw_cell(
    canvas: &mut Canvas,
    fonts: &LoadedFonts,
    scale_ctx: &mut ScaleContext,
    cell: &Cell,
    row: u16,
    col: u16,
    theme: ThemeBg,
) {
    let x0 = PADDING + usize::from(col) * CELL_W;
    let y0 = PADDING + usize::from(row) * CELL_H;
    let span = if cell.is_wide() { 2 } else { 1 };
    let colors = resolve_cell_colors(cell, theme);

    canvas.fill_rect(Rect::new(x0, y0, CELL_W * span, CELL_H), colors.bg);

    let text = cell.contents();
    if let Some(ch) = text.chars().next()
        && !ch.is_whitespace()
    {
        if !draw_geometric_char(canvas, x0, y0, ch, colors.fg) {
            draw_glyph(canvas, fonts, cell.bold(), scale_ctx, ch, x0, y0, colors.fg);
        }
        if cell.underline() {
            canvas.fill_rect(Rect::new(x0, y0 + CELL_H - 2, CELL_W * span, 1), colors.fg);
        }
    }
}

fn draw_cursor(canvas: &mut Canvas, screen: &Screen, theme: ThemeBg) {
    if screen.hide_cursor() {
        return;
    }
    let (row, col) = screen.cursor_position();
    let x0 = PADDING + usize::from(col) * CELL_W;
    let y0 = PADDING + usize::from(row) * CELL_H;
    let color = match theme {
        ThemeBg::Dark => [96, 165, 250],
        ThemeBg::Light => [37, 99, 235],
    };
    canvas.fill_rect(Rect::new(x0, y0 + CELL_H - 3, CELL_W, 2), color);
}

fn pick_font(fonts: &LoadedFonts, bold: bool) -> Option<&[u8]> {
    if bold {
        fonts.bold.as_deref().or(fonts.regular.as_deref())
    } else {
        fonts.regular.as_deref()
    }
}

fn resolve_glyph(fonts: &LoadedFonts, bold: bool, ch: char) -> Option<(FontRef<'_>, u16)> {
    let primary = pick_font(fonts, bold);
    let candidates = [primary, fonts.regular.as_deref(), fonts.symbol.as_deref()];
    for bytes in candidates.into_iter().flatten() {
        if let Some(font) = FontRef::from_index(bytes, 0) {
            let glyph_id = font.charmap().map(ch);
            if glyph_id != 0 {
                return Some((font, glyph_id));
            }
        }
    }
    None
}

#[expect(
    clippy::too_many_arguments,
    reason = "glyph rasterization needs canvas, fonts, bold flag, scaler, char, origin, and color"
)]
fn draw_glyph(
    canvas: &mut Canvas,
    fonts: &LoadedFonts,
    bold: bool,
    scale_ctx: &mut ScaleContext,
    ch: char,
    x0: usize,
    y0: usize,
    color: Rgb,
) {
    let Some((font, glyph_id)) = resolve_glyph(fonts, bold, ch) else {
        draw_fallback_block(canvas, x0, y0, color);
        return;
    };
    let mut scaler = scale_ctx.builder(font).size(FONT_SIZE).hint(true).build();
    let Some(image) = Render::new(&[Source::Outline])
        .format(Format::Alpha)
        .render(&mut scaler, glyph_id)
    else {
        return;
    };
    blit_alpha(canvas, &image, x0, y0, color);
}

fn blit_alpha(
    canvas: &mut Canvas,
    image: &swash::scale::image::Image,
    x0: usize,
    y0: usize,
    color: Rgb,
) {
    let Ok(w) = usize::try_from(image.placement.width) else {
        return;
    };
    let Ok(h) = usize::try_from(image.placement.height) else {
        return;
    };
    let Ok(base_x) = i32::try_from(x0) else {
        return;
    };
    let Ok(base_y) = i32::try_from(y0) else {
        return;
    };
    let gx0 = base_x + image.placement.left;
    let gy0 = base_y + BASELINE_Y - image.placement.top;

    for row_idx in 0..h {
        let Ok(row_offset) = i32::try_from(row_idx) else {
            continue;
        };
        let Ok(dst_y) = usize::try_from(gy0 + row_offset) else {
            continue;
        };
        for col_idx in 0..w {
            let Ok(col_offset) = i32::try_from(col_idx) else {
                continue;
            };
            let Ok(dst_x) = usize::try_from(gx0 + col_offset) else {
                continue;
            };
            let alpha = image.data[row_idx * w + col_idx];
            canvas.blend_pixel(dst_x, dst_y, color, alpha);
        }
    }
}

fn draw_fallback_block(canvas: &mut Canvas, x0: usize, y0: usize, color: Rgb) {
    canvas.fill_rect(Rect::new(x0 + 2, y0 + 4, CELL_W - 4, CELL_H - 8), color);
}

/// Draw crisp geometric Unicode box-drawing and block characters directly on the pixel grid.
fn draw_geometric_char(canvas: &mut Canvas, x0: usize, y0: usize, ch: char, color: Rgb) -> bool {
    let cx = x0 + CELL_W / 2;
    let cy = y0 + CELL_H / 2;
    match ch {
        '─' => canvas.fill_rect(Rect::new(x0, cy, CELL_W, 1), color),
        '━' => canvas.fill_rect(Rect::new(x0, cy.saturating_sub(1), CELL_W, 2), color),
        '│' => canvas.fill_rect(Rect::new(cx, y0, 1, CELL_H), color),
        '┃' => canvas.fill_rect(Rect::new(cx.saturating_sub(1), y0, 2, CELL_H), color),
        '┌' | '╭' => {
            canvas.fill_rect(Rect::new(cx, cy, CELL_W - CELL_W / 2, 1), color);
            canvas.fill_rect(Rect::new(cx, cy, 1, CELL_H - CELL_H / 2), color);
        }
        '┐' | '╮' => {
            canvas.fill_rect(Rect::new(x0, cy, CELL_W / 2 + 1, 1), color);
            canvas.fill_rect(Rect::new(cx, cy, 1, CELL_H - CELL_H / 2), color);
        }
        '└' | '╰' => {
            canvas.fill_rect(Rect::new(cx, cy, CELL_W - CELL_W / 2, 1), color);
            canvas.fill_rect(Rect::new(cx, y0, 1, CELL_H / 2 + 1), color);
        }
        '┘' | '╯' => {
            canvas.fill_rect(Rect::new(x0, cy, CELL_W / 2 + 1, 1), color);
            canvas.fill_rect(Rect::new(cx, y0, 1, CELL_H / 2 + 1), color);
        }
        _ => return draw_junction_or_block(canvas, x0, y0, ch, color),
    }
    true
}

fn draw_junction_or_block(canvas: &mut Canvas, x0: usize, y0: usize, ch: char, color: Rgb) -> bool {
    let cx = x0 + CELL_W / 2;
    let cy = y0 + CELL_H / 2;
    match ch {
        '├' => {
            canvas.fill_rect(Rect::new(cx, y0, 1, CELL_H), color);
            canvas.fill_rect(Rect::new(cx, cy, CELL_W - CELL_W / 2, 1), color);
        }
        '┤' => {
            canvas.fill_rect(Rect::new(cx, y0, 1, CELL_H), color);
            canvas.fill_rect(Rect::new(x0, cy, CELL_W / 2 + 1, 1), color);
        }
        '┬' => {
            canvas.fill_rect(Rect::new(x0, cy, CELL_W, 1), color);
            canvas.fill_rect(Rect::new(cx, cy, 1, CELL_H - CELL_H / 2), color);
        }
        '┴' => {
            canvas.fill_rect(Rect::new(x0, cy, CELL_W, 1), color);
            canvas.fill_rect(Rect::new(cx, y0, 1, CELL_H / 2 + 1), color);
        }
        '┼' => {
            canvas.fill_rect(Rect::new(x0, cy, CELL_W, 1), color);
            canvas.fill_rect(Rect::new(cx, y0, 1, CELL_H), color);
        }
        '█' => canvas.fill_rect(Rect::new(x0, y0, CELL_W, CELL_H), color),
        '▀' => canvas.fill_rect(Rect::new(x0, y0, CELL_W, CELL_H / 2), color),
        '▄' => canvas.fill_rect(Rect::new(x0, cy, CELL_W, CELL_H - CELL_H / 2), color),
        _ => return false,
    }
    true
}

fn load_system_fonts() -> LoadedFonts {
    let regular = find_first_font(&[
        r"C:\Windows\Fonts\CascadiaMono.ttf",
        r"C:\Windows\Fonts\consola.ttf",
        r"C:\Windows\Fonts\lucon.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
        "/System/Library/Fonts/Menlo.ttc",
        "/System/Library/Fonts/SFNSMono.ttf",
    ]);
    let bold = find_first_font(&[
        r"C:\Windows\Fonts\CascadiaMonoPL.ttf",
        r"C:\Windows\Fonts\consolab.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf",
        "/usr/share/fonts/TTF/DejaVuSansMono-Bold.ttf",
    ]);
    let symbol = find_first_font(&[
        r"C:\Windows\Fonts\seguisym.ttf",
        r"C:\Windows\Fonts\seguiemj.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/System/Library/Fonts/Apple Symbols.ttf",
    ]);
    LoadedFonts {
        regular,
        bold,
        symbol,
    }
}

fn find_first_font(candidates: &[&str]) -> Option<Vec<u8>> {
    candidates
        .iter()
        .map(PathBuf::from)
        .find_map(|path| fs::read(path).ok())
}
