//! Styled-span word and grapheme-safe hard wrapping preserving Ratatui styles across lines.

use ratatui::{style::Style, text::Span};
use unicode_segmentation::UnicodeSegmentation;

/// Wraps a sequence of styled spans to `max_w` display columns on word boundaries while preserving
/// each span's style, so continuation lines keep their left gutter prefix.
///
/// Long unbreakable tokens are hard-wrapped on extended grapheme cluster boundaries so combining
/// marks and multi-codepoint emojis (`👍🏽`, `🇫🇷`, ZWJ sequences) are never split mid-cluster.
#[must_use]
pub fn wrap_styled_spans(spans: Vec<Span<'static>>, max_w: usize) -> Vec<Vec<Span<'static>>> {
    if spans.is_empty() || max_w == 0 {
        return vec![Vec::new()];
    }
    let mut rows: Vec<Vec<Span<'static>>> = vec![Vec::new()];
    let mut col = 0_usize;

    for span in spans {
        let style = span.style;
        for token in split_words_preserving_spaces(span.content.as_ref()) {
            let token_w = Span::raw(token).width();
            let is_space = token.chars().all(char::is_whitespace);
            if col > 0 && col + token_w > max_w {
                if is_space {
                    continue;
                }
                rows.push(Vec::new());
                col = 0;
            }
            if token_w > max_w && !is_space {
                push_hard_wrapped(&mut rows, &mut col, token, style, max_w);
            } else if let Some(row) = rows.last_mut() {
                row.push(Span::styled(token.to_owned(), style));
                col += token_w;
            }
        }
    }
    rows
}

fn push_hard_wrapped(
    rows: &mut Vec<Vec<Span<'static>>>,
    col: &mut usize,
    token: &str,
    style: Style,
    max_w: usize,
) {
    let mut chunk = String::new();
    let mut chunk_w = 0_usize;
    for grapheme in token.graphemes(true) {
        let grapheme_w = Span::raw(grapheme).width();
        if *col + chunk_w + grapheme_w > max_w && (!chunk.is_empty() || *col > 0) {
            if !chunk.is_empty()
                && let Some(row) = rows.last_mut()
            {
                row.push(Span::styled(std::mem::take(&mut chunk), style));
            }
            rows.push(Vec::new());
            *col = 0;
            chunk_w = 0;
        }
        chunk.push_str(grapheme);
        chunk_w += grapheme_w;
    }
    if !chunk.is_empty()
        && let Some(row) = rows.last_mut()
    {
        row.push(Span::styled(chunk, style));
        *col += chunk_w;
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

    use super::wrap_styled_spans;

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
}
