//! Accent-bar toast overlay (`  ┃ ! <text>  [Esc]`).

use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};

use crate::{Theme, clear_overlay_rect, sanitize_terminal_text};

/// Visual severity for [`render_banner_toast`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BannerKind {
    /// Error / failure banner (`!` in `theme.error`).
    Error,
    /// Informational banner (`•` in `theme.accent_secondary`).
    Info,
}

/// Renders an accent-bar toast (`  ┃ ! <text>  [Esc]`) anchored above a composer, returning the
/// painted rectangle when non-empty.
pub fn render_banner_toast(
    frame: &mut Frame<'_>,
    bounds: (Rect, Rect, u16),
    kind: BannerKind,
    copy: (&str, &str),
    theme: &Theme,
) -> Option<Rect> {
    let (stream_area, slot_area, overlay_bottom) = bounds;
    let max_h = stream_area.height.saturating_add(slot_area.height).min(3);
    if max_h == 0 {
        return None;
    }
    let (text, dismiss_hint) = copy;
    let safe = sanitize_terminal_text(text);
    let (color, prefix) = match kind {
        BannerKind::Error => (theme.error, "!"),
        BannerKind::Info => (theme.accent_secondary, "•"),
    };
    let line = Line::from(vec![
        Span::styled(
            "  ┃ ",
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!("{prefix} {safe}  "), Style::default().fg(color)),
        Span::styled(
            dismiss_hint.to_owned(),
            Style::default().fg(theme.text_muted),
        ),
    ]);
    let toast = Paragraph::new(line).wrap(Wrap { trim: false });
    let toast_h = u16::try_from(toast.line_count(slot_area.width))
        .unwrap_or(1)
        .clamp(1, max_h);
    let top_y = overlay_bottom.saturating_sub(toast_h).max(stream_area.y);
    let toast_area = Rect::new(slot_area.x, top_y, slot_area.width, toast_h);
    clear_overlay_rect(frame, toast_area);
    frame.render_widget(toast, toast_area);
    Some(toast_area)
}

#[cfg(test)]
mod tests {
    use ratatui::{Terminal, backend::TestBackend, layout::Rect};

    use super::{BannerKind, render_banner_toast};
    use crate::Theme;

    #[test]
    fn zero_height_bounds_do_not_panic() -> Result<(), std::convert::Infallible> {
        let mut terminal = Terminal::new(TestBackend::new(40, 10))?;
        let theme = Theme::monochrome();
        terminal.draw(|frame| {
            let area = render_banner_toast(
                frame,
                (Rect::default(), Rect::default(), 0),
                BannerKind::Error,
                ("network error", "[Esc]"),
                &theme,
            );
            assert_eq!(area, None);
        })?;
        Ok(())
    }
}
