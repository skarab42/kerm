//! Styled-span word and grapheme-safe hard wrapping preserving Ratatui styles across lines.

use ratatui::{
    style::Style,
    text::{Line, Span},
};
use unicode_segmentation::UnicodeSegmentation;

use crate::markdown::LinkedSpan;

/// A single wrapped visual row produced by [`wrap_styled_spans_detailed`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrappedRow {
    /// Styled spans on this visual row.
    pub spans: Vec<Span<'static>>,
    /// `true` when this row is a mid-token hard-wrapped continuation of the previous row.
    pub hard_continuation: bool,
}

/// A single wrapped visual row produced by [`wrap_linked_spans_detailed`], preserving
/// per-span hyperlink metadata across word and hard-wrap boundaries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrappedLinkedRow {
    /// Styled spans with optional hyperlink URLs on this visual row.
    pub spans: Vec<LinkedSpan>,
    /// `true` when this row is a mid-token hard-wrapped continuation of the previous row.
    pub hard_continuation: bool,
}

impl WrappedRow {
    /// Converts this row into a [`Line`], prepending `prefix` on normal/soft-wrapped rows or
    /// `continuation_indent` (plain spaces) on hard-wrapped mid-token continuations.
    #[must_use]
    pub fn into_prefixed_line(
        self,
        prefix: &[Span<'static>],
        continuation_indent: &str,
    ) -> Line<'static> {
        let mut spans = if self.hard_continuation {
            vec![Span::raw(continuation_indent.to_owned())]
        } else {
            prefix.to_vec()
        };
        spans.extend(self.spans);
        Line::from(spans)
    }
}

/// Wraps a sequence of styled spans to `max_w` display columns on word boundaries while preserving
/// each span's style, so continuation lines keep their left gutter prefix.
///
/// Long unbreakable tokens are hard-wrapped on extended grapheme cluster boundaries so combining
/// marks and multi-codepoint emojis (`👍🏽`, `🇫🇷`, ZWJ sequences) are never split mid-cluster.
#[must_use]
pub fn wrap_styled_spans(spans: Vec<Span<'static>>, max_w: usize) -> Vec<Vec<Span<'static>>> {
    wrap_styled_spans_detailed(spans, max_w)
        .into_iter()
        .map(|row| row.spans)
        .collect()
}

/// Wraps a sequence of styled spans to `max_w` display columns with continuation metadata.
///
/// Groups adjacent non-whitespace tokens across span boundaries (e.g. `(` + styled URL + `)`) and
/// flags mid-token hard-wrapped continuation rows via [`WrappedRow::hard_continuation`].
#[must_use]
pub fn wrap_styled_spans_detailed(spans: Vec<Span<'static>>, max_w: usize) -> Vec<WrappedRow> {
    let linked = spans
        .into_iter()
        .map(|span| LinkedSpan {
            span,
            link_url: None,
        })
        .collect();
    wrap_linked_spans_detailed(linked, max_w)
        .into_iter()
        .map(|row| WrappedRow {
            spans: row.spans.into_iter().map(|ls| ls.span).collect(),
            hard_continuation: row.hard_continuation,
        })
        .collect()
}

/// Wraps a sequence of [`LinkedSpan`]s to `max_w` display columns while preserving each span's
/// style, optional hyperlink URL, and [`WrappedLinkedRow::hard_continuation`] metadata.
#[must_use]
pub fn wrap_linked_spans_detailed(spans: Vec<LinkedSpan>, max_w: usize) -> Vec<WrappedLinkedRow> {
    if spans.is_empty() || max_w == 0 {
        return vec![WrappedLinkedRow {
            spans: Vec::new(),
            hard_continuation: false,
        }];
    }
    let mut cursor = WrapCursor {
        rows: vec![WrappedLinkedRow {
            spans: Vec::new(),
            hard_continuation: false,
        }],
        col: 0,
        pending_break: false,
        max_w,
    };
    for unit in group_wrap_units(spans) {
        cursor.push_unit(unit);
    }
    cursor.rows
}

struct WrapPiece {
    text: String,
    style: Style,
    link_url: Option<String>,
}

enum WrapUnit {
    Whitespace(Vec<WrapPiece>),
    Word(Vec<WrapPiece>),
}

impl WrapUnit {
    fn width(&self) -> usize {
        let pieces = match self {
            Self::Whitespace(p) | Self::Word(p) => p,
        };
        pieces.iter().map(|p| Span::raw(&p.text).width()).sum()
    }

    const fn is_whitespace(&self) -> bool {
        matches!(self, Self::Whitespace(_))
    }

    fn into_pieces(self) -> Vec<WrapPiece> {
        match self {
            Self::Whitespace(p) | Self::Word(p) => p,
        }
    }
}

fn group_wrap_units(spans: Vec<LinkedSpan>) -> Vec<WrapUnit> {
    let mut units: Vec<WrapUnit> = Vec::new();
    for linked in spans {
        for token in split_words_preserving_spaces(linked.span.content.as_ref()) {
            let is_space = token.chars().all(char::is_whitespace);
            let piece = WrapPiece {
                text: token.to_owned(),
                style: linked.span.style,
                link_url: linked.link_url.clone(),
            };
            match (units.last_mut(), is_space) {
                (Some(WrapUnit::Whitespace(pieces)), true)
                | (Some(WrapUnit::Word(pieces)), false) => {
                    pieces.push(piece);
                }
                (_, true) => units.push(WrapUnit::Whitespace(vec![piece])),
                (_, false) => units.push(WrapUnit::Word(vec![piece])),
            }
        }
    }
    units
}

struct WrapCursor {
    rows: Vec<WrappedLinkedRow>,
    col: usize,
    pending_break: bool,
    max_w: usize,
}

impl WrapCursor {
    fn start_new_row(&mut self, hard_continuation: bool) {
        self.rows.push(WrappedLinkedRow {
            spans: Vec::new(),
            hard_continuation,
        });
        self.col = 0;
        self.pending_break = false;
    }

    fn push_unit(&mut self, unit: WrapUnit) {
        let unit_w = unit.width();
        let is_space = unit.is_whitespace();
        if self.pending_break {
            if is_space {
                return;
            }
            self.start_new_row(false);
        }
        if self.col > 0 && self.col + unit_w > self.max_w {
            if is_space {
                self.pending_break = true;
                return;
            }
            self.start_new_row(false);
        }
        if unit_w > self.max_w {
            if !is_space {
                self.push_hard_wrapped_pieces(unit.into_pieces());
            }
        } else if let Some(row) = self.rows.last_mut() {
            for piece in unit.into_pieces() {
                row.spans.push(LinkedSpan {
                    span: Span::styled(piece.text, piece.style),
                    link_url: piece.link_url,
                });
            }
            self.col += unit_w;
        }
    }

    fn push_hard_wrapped_pieces(&mut self, pieces: Vec<WrapPiece>) {
        for piece in pieces {
            let mut chunk = String::new();
            let mut chunk_w = 0_usize;
            for grapheme in piece.text.graphemes(true) {
                let grapheme_w = Span::raw(grapheme).width();
                if self.col + chunk_w + grapheme_w > self.max_w
                    && (!chunk.is_empty() || self.col > 0)
                {
                    if !chunk.is_empty()
                        && let Some(row) = self.rows.last_mut()
                    {
                        row.spans.push(LinkedSpan {
                            span: Span::styled(std::mem::take(&mut chunk), piece.style),
                            link_url: piece.link_url.clone(),
                        });
                    }
                    self.start_new_row(true);
                    chunk_w = 0;
                }
                chunk.push_str(grapheme);
                chunk_w += grapheme_w;
            }
            if !chunk.is_empty()
                && let Some(row) = self.rows.last_mut()
            {
                row.spans.push(LinkedSpan {
                    span: Span::styled(chunk, piece.style),
                    link_url: piece.link_url,
                });
                self.col += chunk_w;
            }
        }
    }
}

fn split_words_preserving_spaces(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut in_space = false;
    for (idx, ch) in text.char_indices() {
        let sp = ch.is_whitespace();
        if idx > start && sp != in_space {
            out.push(&text[start..idx]);
            start = idx;
        }
        in_space = sp;
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

#[cfg(test)]
mod tests {
    use ratatui::{
        style::{Color, Modifier, Style},
        text::Span,
    };

    use super::{wrap_styled_spans, wrap_styled_spans_detailed};

    fn row_text(row: &[Span<'static>]) -> String {
        row.iter().map(|s| s.content.as_ref()).collect()
    }

    fn row_width(row: &[Span<'static>]) -> usize {
        row.iter().map(Span::width).sum()
    }

    #[test]
    fn word_wrapping_preserves_styles_across_spans() {
        let bold = Style::default().add_modifier(Modifier::BOLD);
        let accent = Style::default().fg(Color::Cyan);
        let rows = wrap_styled_spans(
            vec![
                Span::styled("hello ", bold),
                Span::styled("world again", accent),
            ],
            11,
        );
        assert_eq!(rows.len(), 2);
        assert_eq!(row_text(&rows[0]), "hello world");
        assert_eq!(rows[0][0].style, bold);
        assert_eq!(rows[0].last().map(|s| s.style), Some(accent));
        assert_eq!(row_text(&rows[1]), "again");
        assert_eq!(rows[1][0].style, accent);
    }

    #[test]
    fn hard_wrapping_preserves_grapheme_clusters_and_respects_width() {
        let token = "👍🏽🇫🇷α\u{0301}👍🏽🇫🇷";
        let max_w = 5;
        let rows = wrap_styled_spans(vec![Span::raw(token)], max_w);
        assert!(rows.len() >= 2);
        for row in &rows {
            assert!(
                row_width(row) <= max_w,
                "row exceeded max_w={max_w}: {:?}",
                row_text(row)
            );
        }
        let reassembled: String = rows.iter().map(|r| row_text(r)).collect();
        assert_eq!(reassembled, token);
        assert!(rows.iter().all(|r| {
            let text = row_text(r);
            !text.contains('\u{1f3fd}') || text.contains("👍🏽")
        }));
        assert!(rows.iter().all(|r| {
            let text = row_text(r);
            !text.contains('\u{0301}') || text.contains("α\u{0301}")
        }));
        assert!(rows.iter().all(|r| {
            let text = row_text(r);
            !text.contains('\u{1f1eb}') || text.contains("🇫🇷")
        }));
    }

    #[test]
    fn handles_empty_spans_and_zero_max_width_without_panicking() {
        assert_eq!(wrap_styled_spans(Vec::new(), 10), vec![Vec::new()]);
        assert_eq!(
            wrap_styled_spans(vec![Span::raw("hello")], 0),
            vec![Vec::new()]
        );
    }

    #[test]
    fn overflowing_whitespace_breaks_line_and_drops_excess_leading_indent() {
        let rows = wrap_styled_spans(vec![Span::raw("hello  x")], 6);
        let texts: Vec<String> = rows.iter().map(|r| row_text(r)).collect();
        assert_eq!(texts, vec!["hello", "x"]);
        assert!(rows.iter().all(|r| row_width(r) <= 6));

        let trailing = wrap_styled_spans(vec![Span::raw("hello   ")], 6);
        assert_eq!(
            trailing.iter().map(|r| row_text(r)).collect::<Vec<_>>(),
            vec!["hello"]
        );

        let indented = wrap_styled_spans(vec![Span::raw("        word")], 6);
        assert_eq!(
            indented.iter().map(|r| row_text(r)).collect::<Vec<_>>(),
            vec!["word"]
        );
        assert!(indented.iter().all(|r| row_width(r) <= 6));
    }

    #[test]
    fn groups_adjacent_non_whitespace_spans_and_flags_hard_continuations() {
        let link = Style::default().add_modifier(Modifier::UNDERLINED);
        let rows = wrap_styled_spans_detailed(
            vec![
                Span::raw("See ("),
                Span::styled("https://example.com/long/path", link),
                Span::raw(")"),
            ],
            20,
        );
        assert_eq!(rows.len(), 3);
        assert_eq!(row_text(&rows[0].spans), "See ");
        assert!(!rows[0].hard_continuation);
        assert_eq!(row_text(&rows[1].spans), "(https://example.com");
        assert!(!rows[1].hard_continuation);
        assert_eq!(row_text(&rows[2].spans), "/long/path)");
        assert!(rows[2].hard_continuation);
    }

    #[test]
    fn wrap_linked_spans_preserves_link_url_and_hard_continuation_across_rows() {
        use super::wrap_linked_spans_detailed;
        use crate::markdown::LinkedSpan;

        let link = Style::default().add_modifier(Modifier::UNDERLINED);
        let url = "https://example.com/very/long/path";
        let rows = wrap_linked_spans_detailed(
            vec![
                LinkedSpan {
                    span: Span::raw("Go "),
                    link_url: None,
                },
                LinkedSpan {
                    span: Span::styled(url, link),
                    link_url: Some(url.to_owned()),
                },
            ],
            16,
        );
        assert_eq!(rows.len(), 4);
        assert!(!rows[0].hard_continuation);
        assert_eq!(rows[0].spans[0].link_url, None);
        assert!(!rows[1].hard_continuation);
        assert_eq!(rows[1].spans[0].link_url.as_deref(), Some(url));
        assert!(rows[2].hard_continuation);
        assert_eq!(rows[2].spans[0].link_url.as_deref(), Some(url));
        assert!(rows[3].hard_continuation);
        assert_eq!(rows[3].spans[0].link_url.as_deref(), Some(url));
        let reassembled: String = rows[1..]
            .iter()
            .flat_map(|r| r.spans.iter())
            .map(|ls| ls.span.content.as_ref())
            .collect();
        assert_eq!(reassembled, url);
    }
}
