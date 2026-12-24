//! Geometric pixel-grid drawing for Unicode box-drawing and block characters.

use super::{CELL_H, CELL_W, Canvas, Rect};
use crate::tui_pilot::contrast::Rgb;

/// Draw crisp geometric Unicode box-drawing and block characters directly on the pixel grid.
pub(super) fn draw_geometric_char(
    canvas: &mut Canvas,
    x0: usize,
    y0: usize,
    ch: char,
    color: Rgb,
) -> bool {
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
