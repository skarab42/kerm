//! Frameless Charm accent-bar toast overlay (`  ┃ ! <text>  [Esc]`).

use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Clear, Paragraph, Wrap},
};

use crate::{Theme, sanitize_terminal_text};

/// Visual severity for [`render_banner_toast`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BannerKind {
    /// Error / failure banner (`!` in `theme.error`).
    Error,
    /// Informational banner (`•` in `theme.accent_secondary`).
    Info,
}

/// Renders a frameless Charm accent-bar toast (`  ┃ ! <text>  [Esc]`) anchored above a composer.
pub fn render_banner_toast(
    frame: &mut Frame<'_>,
    bounds: (Rect, Rect, u16),
    kind: BannerKind,
    copy: (&str, &str),
    theme: &Theme,
) {
    let (stream_area, slot_area, overlay_bottom) = bounds;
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
    let max_h = stream_area.height.saturating_add(slot_area.height).min(3);
    let toast_h = u16::try_from(toast.line_count(slot_area.width))
        .unwrap_or(1)
        .clamp(1, max_h);
    let top_y = overlay_bottom.saturating_sub(toast_h).max(stream_area.y);
    let toast_area = Rect::new(slot_area.x, top_y, slot_area.width, toast_h);
    frame.render_widget(Clear, toast_area);
    frame.render_widget(toast, toast_area);
}
