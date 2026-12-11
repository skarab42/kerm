//! Styled-span word and hard wrapping preserving Ratatui styles across continuation lines.

use ratatui::{style::Style, text::Span};

/// Wraps a sequence of styled spans to `max_w` display columns on word boundaries while preserving
/// each span's style, so continuation lines keep their left gutter prefix.
pub(super) fn wrap_styled_spans(
    spans: Vec<Span<'static>>,
    max_w: usize,
) -> Vec<Vec<Span<'static>>> {
    if spans.is_empty() {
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
    for ch in token.chars() {
        let mut utf8 = [0_u8; 4];
        let ch_w = Span::raw(&*ch.encode_utf8(&mut utf8)).width();
        if *col + chunk_w + ch_w > max_w && (!chunk.is_empty() || *col > 0) {
            if !chunk.is_empty()
                && let Some(row) = rows.last_mut()
            {
                row.push(Span::styled(std::mem::take(&mut chunk), style));
            }
            rows.push(Vec::new());
            *col = 0;
            chunk_w = 0;
        }
        chunk.push(ch);
        chunk_w += ch_w;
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
