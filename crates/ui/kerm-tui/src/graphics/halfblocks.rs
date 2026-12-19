//! Universal truecolor half-block (`▀`) frame renderer for Ratatui.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::RgbaFrame;

/// Renders an [`RgbaFrame`] into truecolor half-block (`▀`) Ratatui lines fitting `max_w × max_h`.
#[must_use]
pub fn render_frame_halfblocks(frame: &RgbaFrame, max_w: u16, max_h: u16) -> Vec<Line<'static>> {
    if frame.width == 0 || frame.height == 0 || max_w == 0 || max_h == 0 {
        return Vec::new();
    }
    let (draw_w, draw_h_px) = fit_aspect(frame.width, frame.height, max_w, max_h);
    let draw_rows = usize::from(draw_h_px.div_ceil(2).max(1));
    let draw_w = usize::from(draw_w);
    let draw_h_px = usize::from(draw_h_px);
    let src_w = frame.width as usize;
    let src_h = frame.height as usize;
    let pad_left = usize::from(max_w).saturating_sub(draw_w) / 2;

    let mut lines = Vec::with_capacity(draw_rows);
    for row in 0..draw_rows {
        let mut spans = Vec::with_capacity(draw_w + 1);
        if pad_left > 0 {
            spans.push(Span::raw(" ".repeat(pad_left)));
        }
        let y_top = super::map_coord(row * 2, src_h, draw_h_px);
        let y_bot = super::map_coord(row * 2 + 1, src_h, draw_h_px);
        for col in 0..draw_w {
            let x = super::map_coord(col, src_w, draw_w);
            let top = sample_rgb(frame, x, y_top);
            let bot = sample_rgb(frame, x, y_bot);
            spans.push(Span::styled("▀", Style::default().fg(top).bg(bot)));
        }
        lines.push(Line::from(spans));
    }
    lines
}

/// Renders an [`RgbaFrame`] as truecolor half-blocks (`▀`) vertically centered inside `area`.
pub fn render_halfblocks_centered(frame: &mut Frame<'_>, area: Rect, img: &RgbaFrame) {
    let lines = render_frame_halfblocks(img, area.width, area.height);
    let pad_top = area
        .height
        .saturating_sub(u16::try_from(lines.len()).unwrap_or(0))
        / 2;
    let draw_area = Rect::new(
        area.x,
        area.y.saturating_add(pad_top),
        area.width,
        area.height.saturating_sub(pad_top),
    );
    frame.render_widget(Paragraph::new(lines), draw_area);
}

fn fit_aspect(src_w: u32, src_h: u32, max_w: u16, max_h: u16) -> (u16, u16) {
    let avail_w = u64::from(max_w);
    let avail_h = u64::from(max_h) * 2;
    let sw = u64::from(src_w);
    let sh = u64::from(src_h);
    let (w, h) = if sw * avail_h >= sh * avail_w {
        let h = (sh * avail_w).div_ceil(sw).max(1);
        (avail_w, h.min(avail_h))
    } else {
        let w = (sw * avail_h).div_ceil(sh).max(1);
        (w.min(avail_w), avail_h)
    };
    (
        u16::try_from(w).unwrap_or(max_w).max(1),
        u16::try_from(h)
            .unwrap_or_else(|_| max_h.saturating_mul(2))
            .max(1),
    )
}

fn sample_rgb(frame: &RgbaFrame, col: usize, row: usize) -> Color {
    let (red, green, blue) = super::sample_matte_rgb(frame, col, row);
    Color::Rgb(red, green, blue)
}
