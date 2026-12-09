//! 7×7 dot-matrix brand glyphs shared across `kerm` TUI onboarding and lobby screens.

use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::{components::dividers::render_horizontal_divider, theme::Theme};

/// Display width (in terminal columns) of a 7×7 dot-matrix glyph (`● · · · · · ●`).
pub const BRAND_GLYPH_WIDTH: u16 = 13;

/// Display height (in terminal rows) of a 7×7 dot-matrix glyph.
pub const BRAND_GLYPH_HEIGHT: u16 = 7;

/// Minimum height required to render the glyph plus its `KRM-XX` module code underneath.
pub const BRAND_PANEL_HEIGHT: u16 = 9;

/// Canonical 7×7 dot-matrix glyphs for the `kerm` suite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrandIcon {
    /// Suite master `K` mark (`KRM-00`).
    Kerm,
    /// `kerm-chat` speech bubble with typing dots (`KRM-01`).
    Chat,
    /// `kerm-meet` three-bar voice waves (`KRM-02`).
    Meet,
    /// `kerm-mail` envelope (`KRM-03`).
    Mail,
    /// `kerm-drive` cloud folder (`KRM-04`).
    Drive,
    /// `kerm-cal` calendar grid (`KRM-05`).
    Cal,
    /// `kerm-contacts` directory silhouette (`KRM-06`).
    Contacts,
    /// `kerm-paste` encrypted snippet clipboard (`KRM-07`).
    Paste,
    /// `kerm-transfer` file transfer arrow (`KRM-08`).
    Transfer,
    /// `kerm-euria` AI sparkle (`KRM-09`).
    Euria,
}

const MATRIX_KERM: [[u8; 7]; 7] = [
    [0, 1, 0, 0, 0, 2, 0],
    [0, 1, 0, 0, 2, 0, 0],
    [0, 1, 0, 2, 0, 0, 0],
    [0, 1, 1, 0, 0, 0, 0],
    [0, 1, 0, 1, 0, 0, 0],
    [0, 1, 0, 0, 1, 0, 0],
    [0, 1, 0, 0, 0, 1, 0],
];

const MATRIX_CHAT: [[u8; 7]; 7] = [
    [0, 1, 1, 1, 1, 1, 0],
    [1, 0, 0, 0, 0, 0, 1],
    [1, 2, 0, 2, 0, 2, 1],
    [1, 0, 0, 0, 0, 0, 1],
    [0, 1, 1, 1, 1, 1, 0],
    [0, 0, 1, 0, 0, 0, 0],
    [0, 1, 0, 0, 0, 0, 0],
];

const MATRIX_MEET: [[u8; 7]; 7] = [
    [0, 0, 0, 2, 0, 0, 0],
    [0, 0, 0, 2, 0, 0, 0],
    [0, 1, 0, 2, 0, 1, 0],
    [0, 1, 0, 2, 0, 1, 0],
    [0, 1, 0, 2, 0, 1, 0],
    [0, 0, 0, 2, 0, 0, 0],
    [0, 0, 0, 2, 0, 0, 0],
];

const MATRIX_MAIL: [[u8; 7]; 7] = [
    [0, 0, 0, 0, 0, 0, 0],
    [1, 1, 1, 1, 1, 1, 1],
    [1, 2, 0, 0, 0, 2, 1],
    [1, 0, 2, 0, 2, 0, 1],
    [1, 0, 0, 2, 0, 0, 1],
    [1, 0, 0, 0, 0, 0, 1],
    [1, 1, 1, 1, 1, 1, 1],
];

const MATRIX_DRIVE: [[u8; 7]; 7] = [
    [0, 0, 0, 0, 0, 0, 0],
    [0, 2, 2, 0, 0, 0, 0],
    [1, 1, 1, 1, 1, 1, 0],
    [1, 0, 0, 0, 0, 0, 1],
    [1, 0, 2, 2, 2, 0, 1],
    [1, 0, 0, 0, 0, 0, 1],
    [1, 1, 1, 1, 1, 1, 1],
];

const MATRIX_CAL: [[u8; 7]; 7] = [
    [0, 2, 0, 0, 0, 2, 0],
    [1, 1, 1, 1, 1, 1, 1],
    [1, 0, 0, 0, 0, 0, 1],
    [1, 0, 1, 0, 1, 0, 1],
    [1, 0, 0, 0, 0, 0, 1],
    [1, 0, 1, 0, 2, 0, 1],
    [1, 1, 1, 1, 1, 1, 1],
];

const MATRIX_CONTACTS: [[u8; 7]; 7] = [
    [0, 0, 2, 2, 2, 0, 0],
    [0, 0, 2, 0, 2, 0, 0],
    [0, 0, 2, 2, 2, 0, 0],
    [0, 0, 0, 0, 0, 0, 0],
    [0, 1, 1, 1, 1, 1, 0],
    [1, 0, 0, 0, 0, 0, 1],
    [1, 1, 1, 1, 1, 1, 1],
];

const MATRIX_PASTE: [[u8; 7]; 7] = [
    [0, 0, 2, 2, 2, 0, 0],
    [0, 1, 0, 0, 0, 1, 0],
    [0, 1, 0, 0, 0, 1, 0],
    [0, 1, 0, 2, 2, 1, 0],
    [0, 1, 0, 2, 0, 1, 0],
    [0, 1, 0, 0, 0, 1, 0],
    [0, 1, 1, 1, 1, 1, 0],
];

const MATRIX_TRANSFER: [[u8; 7]; 7] = [
    [0, 0, 2, 2, 2, 2, 0],
    [0, 0, 0, 0, 2, 2, 0],
    [0, 0, 0, 2, 0, 2, 0],
    [0, 0, 2, 0, 0, 2, 0],
    [1, 0, 0, 0, 0, 0, 1],
    [1, 0, 0, 0, 0, 0, 1],
    [1, 1, 1, 1, 1, 1, 1],
];

const MATRIX_EURIA: [[u8; 7]; 7] = [
    [0, 0, 0, 2, 0, 0, 0],
    [0, 1, 0, 2, 0, 0, 0],
    [0, 0, 2, 2, 2, 0, 0],
    [2, 2, 2, 1, 2, 2, 2],
    [0, 0, 2, 2, 2, 0, 0],
    [0, 0, 0, 2, 0, 1, 0],
    [0, 0, 0, 2, 0, 0, 0],
];

impl BrandIcon {
    /// Returns the hardware-style module serial code (`KRM-00` .. `KRM-09`).
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Kerm => "KRM-00",
            Self::Chat => "KRM-01",
            Self::Meet => "KRM-02",
            Self::Mail => "KRM-03",
            Self::Drive => "KRM-04",
            Self::Cal => "KRM-05",
            Self::Contacts => "KRM-06",
            Self::Paste => "KRM-07",
            Self::Transfer => "KRM-08",
            Self::Euria => "KRM-09",
        }
    }

    /// Returns the 7×7 dot matrix where `0` = subtle grid dot, `1` = foreground dot, `2` = accent dot.
    #[must_use]
    pub const fn matrix(self) -> [[u8; 7]; 7] {
        match self {
            Self::Kerm => MATRIX_KERM,
            Self::Chat => MATRIX_CHAT,
            Self::Meet => MATRIX_MEET,
            Self::Mail => MATRIX_MAIL,
            Self::Drive => MATRIX_DRIVE,
            Self::Cal => MATRIX_CAL,
            Self::Contacts => MATRIX_CONTACTS,
            Self::Paste => MATRIX_PASTE,
            Self::Transfer => MATRIX_TRANSFER,
            Self::Euria => MATRIX_EURIA,
        }
    }
}

/// Builds the 7 styled terminal lines representing `icon` with a subtle background dot grid.
#[must_use]
pub fn brand_glyph_lines(icon: BrandIcon, theme: &Theme) -> Vec<Line<'static>> {
    let dim_style = if theme.monochrome {
        Style::default().add_modifier(Modifier::DIM)
    } else {
        Style::default().fg(theme.divider)
    };
    let fg_style = Style::default().fg(theme.text);
    let accent_style = if theme.monochrome {
        Style::default().add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.accent)
    };

    icon.matrix()
        .into_iter()
        .map(|row| {
            let mut spans = Vec::with_capacity(13);
            for (col, cell) in row.into_iter().enumerate() {
                if col > 0 {
                    spans.push(Span::raw(" "));
                }
                let span = match cell {
                    1 => Span::styled("●", fg_style),
                    2 => Span::styled("●", accent_style),
                    _ => Span::styled("·", dim_style),
                };
                spans.push(span);
            }
            Line::from(spans)
        })
        .collect()
}

/// Renders the 7×7 dot-matrix glyph (and its `KRM-XX` serial code when height permits)
/// inside `area`, optically aligned near the top of the panel.
pub fn render_brand_panel(frame: &mut Frame<'_>, area: Rect, icon: BrandIcon, theme: &Theme) {
    if area.width < BRAND_GLYPH_WIDTH || area.height < BRAND_GLYPH_HEIGHT {
        return;
    }

    let mut lines = brand_glyph_lines(icon, theme);
    if area.height >= BRAND_PANEL_HEIGHT {
        lines.push(Line::default());
        lines.push(Line::from(Span::styled(
            icon.code(),
            Style::default().fg(theme.text_muted),
        )));
    }

    let content_height = u16::try_from(lines.len()).unwrap_or(BRAND_GLYPH_HEIGHT);
    let top_pad = u16::from(area.height > content_height);
    let target = Rect::new(
        area.x,
        area.y.saturating_add(top_pad),
        area.width,
        content_height,
    );
    frame.render_widget(Paragraph::new(lines).alignment(Alignment::Center), target);
}

/// Minimum container width required to display the side-by-side brand glyph column.
const BRAND_CARD_MIN_WIDTH: u16 = 68;

/// Splits a frameless centered composition into an optional left brand panel (7×7 dot-matrix
/// glyph + `KRM-XX` code + clean whitespace gap) and returns the right-hand form area.
///
/// Falls back to the full area on narrow/short terminals so content never clips.
pub fn split_brand_card(frame: &mut Frame<'_>, area: Rect, icon: BrandIcon, theme: &Theme) -> Rect {
    if area.width < BRAND_CARD_MIN_WIDTH || area.height < BRAND_PANEL_HEIGHT {
        return area;
    }

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(BRAND_GLYPH_WIDTH),
            Constraint::Length(4),
            Constraint::Min(44),
        ])
        .split(area);
    render_brand_panel(frame, cols[0], icon, theme);
    cols[2]
}

/// Renders a 2-row frameless brand header (` brand ` pill + title on row 0, subtle rule on row 1).
pub fn render_brand_card_header(
    frame: &mut Frame<'_>,
    area: Rect,
    brand: &str,
    title: &str,
    theme: &Theme,
) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1)])
        .split(area);

    let header = Line::from(vec![
        Span::styled(format!(" {brand} "), theme.pill_style()),
        Span::raw("  "),
        Span::styled(
            title,
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
        ),
    ]);
    frame.render_widget(Paragraph::new(header), rows[0]);

    if area.height >= 2 {
        render_horizontal_divider(frame, rows[1], theme, false);
    }
}

#[cfg(test)]
mod tests {
    use ratatui::{Terminal, backend::TestBackend, layout::Rect};

    use super::{
        BRAND_GLYPH_HEIGHT, BRAND_GLYPH_WIDTH, BrandIcon, brand_glyph_lines, render_brand_panel,
    };
    use crate::theme::{Theme, ThemePreset};

    #[test]
    fn glyph_lines_have_expected_dimensions_for_every_icon() {
        let theme = Theme::from_preset(ThemePreset::Charm);
        let all = [
            BrandIcon::Kerm,
            BrandIcon::Chat,
            BrandIcon::Meet,
            BrandIcon::Mail,
            BrandIcon::Drive,
            BrandIcon::Cal,
            BrandIcon::Contacts,
            BrandIcon::Paste,
            BrandIcon::Transfer,
            BrandIcon::Euria,
        ];
        for icon in all {
            let lines = brand_glyph_lines(icon, &theme);
            assert_eq!(lines.len(), usize::from(BRAND_GLYPH_HEIGHT));
            for line in lines {
                assert_eq!(line.width(), usize::from(BRAND_GLYPH_WIDTH));
            }
        }
    }

    #[test]
    fn brand_panel_renders_glyph_and_code_in_normal_and_monochrome_themes()
    -> Result<(), std::convert::Infallible> {
        for theme in [Theme::from_preset(ThemePreset::Charm), Theme::monochrome()] {
            let backend = TestBackend::new(15, 11);
            let mut terminal = Terminal::new(backend)?;
            terminal.draw(|frame| {
                render_brand_panel(frame, Rect::new(0, 0, 15, 11), BrandIcon::Meet, &theme);
            })?;

            let rendered: String = (0..11)
                .map(|y| {
                    (0..15)
                        .map(|x| terminal.backend().buffer()[(x, y)].symbol())
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
                .join("\n");

            assert!(rendered.contains("· · · ● · · ·"));
            assert!(rendered.contains("· ● · ● · ● ·"));
            assert!(rendered.contains("KRM-02"));
        }
        Ok(())
    }

    #[test]
    fn brand_panel_skips_rendering_when_area_is_too_small() -> Result<(), std::convert::Infallible>
    {
        let theme = Theme::from_preset(ThemePreset::Charm);
        let backend = TestBackend::new(10, 5);
        let mut terminal = Terminal::new(backend)?;
        terminal.draw(|frame| {
            render_brand_panel(frame, Rect::new(0, 0, 10, 5), BrandIcon::Chat, &theme);
        })?;

        let rendered: String = (0..5)
            .map(|y| {
                (0..10)
                    .map(|x| terminal.backend().buffer()[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!rendered.contains('●'));
        Ok(())
    }
}
