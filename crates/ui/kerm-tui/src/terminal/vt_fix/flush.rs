//! VT100 emission helpers for [`super::FrameFixes`] (BCE `EL`, BCE `ECH`, split-pane re-anchors,
//! and modal right-border redraws).

use std::io::Write;

use ratatui::backend::{Backend, IntoTermina as _};
use termina::{
    escape::csi::{Csi, Edit, EraseInLine, Sgr},
    style::ColorSpec,
};

use super::{BorderCell, LineTail, RectRowClear, SplitRowReanchor};
use crate::terminal::move_to_csi;

/// Re-anchors split-pane divider + right-pane rows with explicit `MoveTo` and BCE `EL` (`\x1b[0K`).
pub fn flush_split_reanchors<B: Backend>(
    reanchors: &[SplitRowReanchor],
    backend: &mut B,
    out: &mut impl Write,
) where
    B::Error: std::fmt::Display,
{
    if reanchors.is_empty() {
        return;
    }
    if let Err(err) = clear_split_rows(reanchors, out) {
        tracing::warn!(error = %err, "failed to clear split-pane reanchor rows");
    }
    if let Err(err) = redraw_split_rows(reanchors, backend) {
        tracing::warn!(error = %err, "failed to redraw split-pane reanchor rows");
    }
    let right_tails: Vec<LineTail> = reanchors.iter().filter_map(|r| r.right_tail).collect();
    flush_line_tails(&right_tails, out);
}

fn clear_split_rows(reanchors: &[SplitRowReanchor], out: &mut impl Write) -> std::io::Result<()> {
    let erase_eol = Csi::Edit(Edit::EraseInLine(EraseInLine::EraseToEndOfLine));
    for row in reanchors {
        write!(
            out,
            "{}{}{erase_eol}",
            move_to_csi(row.clear_from_x, row.y),
            Csi::Sgr(Sgr::Background(row.clear_bg.into_termina())),
        )?;
    }
    write!(out, "{}", Csi::Sgr(Sgr::Background(ColorSpec::Reset)))?;
    out.flush()
}

fn redraw_split_rows<B: Backend>(
    reanchors: &[SplitRowReanchor],
    backend: &mut B,
) -> Result<(), B::Error> {
    for row in reanchors {
        let iter = row.cells.iter().map(|(x, cell)| (*x, row.y, cell));
        backend.draw(iter)?;
    }
    backend.flush()
}

/// Emits VT100 `EL` (`CSI 0K`) with BCE background color at each [`LineTail`] so `ConPTY`/`xterm.js`
/// never leaves stranded trailing characters after incremental scrolling while preserving tonal
/// surface backgrounds.
pub fn flush_line_tails(tails: &[LineTail], out: &mut impl Write) {
    if tails.is_empty() {
        return;
    }
    let erase_eol = Csi::Edit(Edit::EraseInLine(EraseInLine::EraseToEndOfLine));
    for tail in tails {
        if let Err(err) = write!(
            out,
            "{}{}{erase_eol}",
            move_to_csi(tail.x, tail.y),
            Csi::Sgr(Sgr::Background(tail.bg.into_termina())),
        ) {
            tracing::warn!(error = %err, row = tail.y, "failed to queue line-tail clear");
        }
    }
    if let Err(err) =
        write!(out, "{}", Csi::Sgr(Sgr::Background(ColorSpec::Reset))).and_then(|()| out.flush())
    {
        tracing::warn!(error = %err, "failed to flush line-tail clears");
    }
}

/// Emits ECMA-48 `ECH` (`CSI <n> X`) with BCE background color for each row clear so modal
/// interiors wipe ghost characters without disturbing surrounding borders or tonal surfaces.
pub fn flush_interior_clears(clears: &[RectRowClear], out: &mut impl Write) {
    if clears.is_empty() {
        return;
    }
    for clear in clears.iter().filter(|c| c.count > 0) {
        if let Err(err) = write!(
            out,
            "{}{}{}",
            move_to_csi(clear.x, clear.y),
            Csi::Sgr(Sgr::Background(clear.bg.into_termina())),
            Csi::Edit(Edit::EraseCharacter(u32::from(clear.count))),
        ) {
            tracing::warn!(error = %err, row = clear.y, "failed to write interior clear");
        }
    }
    if let Err(err) =
        write!(out, "{}", Csi::Sgr(Sgr::Background(ColorSpec::Reset))).and_then(|()| out.flush())
    {
        tracing::warn!(error = %err, "failed to flush interior clears");
    }
}

pub(super) fn flush_modal_borders<B: Backend>(borders: &[BorderCell], backend: &mut B)
where
    B::Error: std::fmt::Display,
{
    if borders.is_empty() {
        return;
    }
    let iter = borders.iter().map(|b| (b.x, b.y, &b.cell));
    if let Err(err) = backend.draw(iter).and_then(|()| backend.flush()) {
        tracing::warn!(error = %err, "failed to redraw modal right borders");
    }
}
