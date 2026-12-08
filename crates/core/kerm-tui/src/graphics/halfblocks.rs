//! Universal truecolor half-block (`▀`) frame renderer for Ratatui.

use ratatui::{
    style::{Color, Style},
    text::{Line, Span},
};

use super::RgbaFrame;

/// Renders an [`RgbaFrame`] into truecolor half-block (`▀`) Ratatui lines fitting `max_w × max_h`.
#[must_use]
pub fn render_frame_halfblocks(frame: &RgbaFrame, max_w: u16, max_h: u16) -> Vec<Line<'static>> {
    if frame.width == 0 || frame.height == 0 || max_w == 0 || max_h == 0 {
        return Vec::new();
    }
    let (draw_w, draw_h_px) = fit_aspect(frame.width, frame.height, max_w, max_h);
    let draw_rows = draw_h_px.div_ceil(2).max(1);
    let pad_left = usize::from(max_w).saturating_sub(usize::from(draw_w)) / 2;

    let mut lines = Vec::with_capacity(usize::from(draw_rows));
    for row in 0..draw_rows {
        let mut spans = Vec::with_capacity(usize::from(draw_w) + 1);
        if pad_left > 0 {
            spans.push(Span::raw(" ".repeat(pad_left)));
        }
        let y_top = map_coord(u32::from(row) * 2, u32::from(draw_h_px), frame.height);
        let y_bot = map_coord(u32::from(row) * 2 + 1, u32::from(draw_h_px), frame.height);
        for col in 0..draw_w {
            let x = map_coord(u32::from(col), u32::from(draw_w), frame.width);
            let top = sample_rgb(frame, x, y_top);
            let bot = sample_rgb(frame, x, y_bot);
            spans.push(Span::styled("▀", Style::default().fg(top).bg(bot)));
        }
        lines.push(Line::from(spans));
    }
    lines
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

fn map_coord(dst: u32, dst_len: u32, src_len: u32) -> u32 {
    if dst_len == 0 || src_len == 0 {
        return 0;
    }
    let mapped = u64::from(dst) * u64::from(src_len) / u64::from(dst_len);
    u32::try_from(mapped).unwrap_or(0).min(src_len - 1)
}

fn sample_rgb(frame: &RgbaFrame, col: u32, row: u32) -> Color {
    let (red, green, blue) = super::sample_matte_rgb(frame, col, row);
    Color::Rgb(red, green, blue)
}
