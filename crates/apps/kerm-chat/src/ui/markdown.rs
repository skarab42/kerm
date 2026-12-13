//! Theme-aware Markdown rendering shared across posts, permalink quotes, and file previews.

use kerm_tui::Theme;
use ratatui::{
    style::{Color, Style},
    text::Text,
};
use tui_markdown::{AlertKind, Options, StyleSheet};

/// `tui-markdown` stylesheet that maps GFM alert styles to the active [`Theme`].
#[derive(Clone, Copy, Debug)]
struct ChatMarkdownStyle {
    theme: Theme,
}

impl StyleSheet for ChatMarkdownStyle {
    fn alert(&self, kind: AlertKind) -> Style {
        if self.theme.monochrome {
            return Style::default().fg(Color::Reset);
        }
        let color = match kind {
            AlertKind::Note => self.theme.accent_secondary,
            AlertKind::Tip => self.theme.status_online,
            AlertKind::Important => self.theme.accent,
            AlertKind::Warning => self.theme.status_away,
            AlertKind::Caution => self.theme.error,
        };
        Style::default().fg(color)
    }
}

/// Renders Markdown using the active [`Theme`] stylesheet so GFM alerts respect monochrome mode.
pub(super) fn render_markdown<'a>(input: &'a str, theme: &Theme) -> Text<'a> {
    let options = Options::new(ChatMarkdownStyle { theme: *theme });
    tui_markdown::from_str_with_options(input, &options)
}
