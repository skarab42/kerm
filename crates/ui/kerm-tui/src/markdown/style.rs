//! `tui-markdown` stylesheet mapped exclusively to [`Theme`] semantic tokens.

use ratatui::style::{Color, Modifier, Style};
use tui_markdown::{AlertKind, StyleSheet};

use crate::Theme;

/// Full `tui-markdown` stylesheet mapped exclusively to [`Theme`] semantic tokens.
///
/// Never uses hardcoded ANSI colors or opaque dark/light backgrounds; in monochrome (`NO_COLOR`)
/// mode it emits zero foreground or background colors and relies solely on terminal modifiers.
#[derive(Clone, Copy, Debug)]
pub(super) struct KermMarkdownStyle {
    pub(super) theme: Theme,
}

impl KermMarkdownStyle {
    const fn fg(&self, color: Color) -> Style {
        if self.theme.monochrome {
            Style::new()
        } else {
            Style::new().fg(color)
        }
    }

    const fn fg_or_mod(&self, color: Color, mono_mod: Modifier) -> Style {
        if self.theme.monochrome {
            Style::new().add_modifier(mono_mod)
        } else {
            Style::new().fg(color)
        }
    }

    /// Subtle muted style used for fenced code block language headers (`─ lang`).
    pub(super) const fn code_header(&self) -> Style {
        self.fg(self.theme.text_muted).add_modifier(Modifier::DIM)
    }
}

impl StyleSheet for KermMarkdownStyle {
    fn heading(&self, level: u8) -> Style {
        match level {
            1 => self
                .fg(self.theme.accent)
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
            2 => self.fg(self.theme.accent).add_modifier(Modifier::BOLD),
            3 => self
                .fg(self.theme.accent_secondary)
                .add_modifier(Modifier::BOLD),
            _ => self
                .fg(self.theme.accent_secondary)
                .add_modifier(Modifier::ITALIC),
        }
    }

    fn code(&self) -> Style {
        self.fg_or_mod(self.theme.accent_secondary, Modifier::DIM)
    }

    fn link(&self) -> Style {
        self.fg(self.theme.accent_secondary)
            .add_modifier(Modifier::UNDERLINED)
    }

    fn blockquote(&self) -> Style {
        self.fg_or_mod(self.theme.text_muted, Modifier::DIM)
            .add_modifier(Modifier::ITALIC)
    }

    fn heading_meta(&self) -> Style {
        self.fg(self.theme.text_muted).add_modifier(Modifier::DIM)
    }

    fn heading_marker(&self, _level: u8) -> &'static str {
        ""
    }

    fn metadata_block(&self) -> Style {
        self.fg_or_mod(self.theme.text_muted, Modifier::DIM)
    }

    fn html(&self) -> Style {
        self.fg(self.theme.text_muted).add_modifier(Modifier::DIM)
    }

    fn math_inline(&self) -> Style {
        Style::default()
    }

    fn math_display(&self) -> Style {
        Style::default()
    }

    fn footnote_ref(&self) -> Style {
        self.fg(self.theme.text_muted)
            .add_modifier(Modifier::DIM | Modifier::ITALIC)
    }

    fn footnote_def(&self) -> Style {
        self.fg(self.theme.text_muted).add_modifier(Modifier::DIM)
    }

    fn definition_term(&self) -> Style {
        Style::default().add_modifier(Modifier::BOLD)
    }

    fn definition_description(&self) -> Style {
        Style::default()
    }

    fn alert(&self, kind: AlertKind) -> Style {
        if self.theme.monochrome {
            return Style::default();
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

    fn table_header(&self) -> Style {
        self.fg(self.theme.accent).add_modifier(Modifier::BOLD)
    }

    fn table_cell(&self) -> Style {
        Style::default()
    }

    fn table_border(&self) -> Style {
        self.fg_or_mod(self.theme.divider, Modifier::DIM)
    }

    fn list_marker(&self) -> Style {
        self.fg_or_mod(self.theme.accent_secondary, Modifier::BOLD)
    }

    fn image_alt(&self) -> Style {
        self.fg(self.theme.text_muted)
            .add_modifier(Modifier::DIM | Modifier::ITALIC)
    }
}
