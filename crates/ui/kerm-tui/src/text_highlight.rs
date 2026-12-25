//! Unicode-safe case-insensitive search term highlighting into Ratatui [`Span`]s.

use ratatui::{style::Style, text::Span};

/// Splits `text` into styled [`Span`]s, applying `highlight_style` to every case-insensitive
/// occurrence of any non-empty term in `terms` and `base_style` everywhere else.
///
/// Overlapping or adjacent matches across terms are merged into a single highlighted span.
/// Handles Unicode case-folding length changes (such as `İ` or `K`) without ever slicing
/// mid-UTF-8 character boundary.
///
/// When `terms` is empty or produces no matches, returns `vec![Span::styled(text, base_style)]`.
#[must_use]
pub fn highlight_spans<'a>(
    text: &'a str,
    terms: &[String],
    base_style: Style,
    highlight_style: Style,
) -> Vec<Span<'a>> {
    if text.is_empty() || terms.is_empty() {
        return vec![Span::styled(text, base_style)];
    }

    let needles: Vec<String> = terms
        .iter()
        .filter(|term| !term.is_empty())
        .map(|term| term.to_lowercase())
        .filter(|needle| !needle.is_empty())
        .collect();
    if needles.is_empty() {
        return vec![Span::styled(text, base_style)];
    }

    let (lower_text, byte_to_orig) = build_folded_index(text);
    let mut ranges = Vec::new();
    for needle in &needles {
        collect_matches(&lower_text, &byte_to_orig, needle, &mut ranges);
    }

    if ranges.is_empty() {
        return vec![Span::styled(text, base_style)];
    }

    let merged = merge_ranges(ranges);
    build_spans(text, &merged, base_style, highlight_style)
}

fn build_folded_index(text: &str) -> (String, Vec<(usize, usize)>) {
    let mut lower_text = String::with_capacity(text.len());
    let mut byte_to_orig = Vec::with_capacity(text.len());

    for (orig_start, ch) in text.char_indices() {
        let orig_end = orig_start + ch.len_utf8();
        for lower_ch in ch.to_lowercase() {
            let before = lower_text.len();
            lower_text.push(lower_ch);
            let added = lower_text.len() - before;
            for _ in 0..added {
                byte_to_orig.push((orig_start, orig_end));
            }
        }
    }

    (lower_text, byte_to_orig)
}

fn collect_matches(
    lower_text: &str,
    byte_to_orig: &[(usize, usize)],
    needle: &str,
    out: &mut Vec<(usize, usize)>,
) {
    let mut search_from = 0;
    while let Some(haystack) = lower_text.get(search_from..) {
        let Some(rel) = haystack.find(needle) else {
            break;
        };
        let match_start = search_from + rel;
        let match_end = match_start + needle.len();
        if let (Some(&(orig_start, _)), Some(&(_, orig_end))) = (
            byte_to_orig.get(match_start),
            byte_to_orig.get(match_end.saturating_sub(1)),
        ) && orig_start < orig_end
        {
            out.push((orig_start, orig_end));
        }

        let step = lower_text
            .get(match_start..)
            .and_then(|rest| rest.chars().next())
            .map_or(1, char::len_utf8);
        search_from = match_start + step;
    }
}

fn merge_ranges(mut ranges: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
    ranges.sort_unstable();
    let mut merged: Vec<(usize, usize)> = Vec::with_capacity(ranges.len());
    for (start, end) in ranges {
        if let Some(last) = merged.last_mut()
            && start <= last.1
        {
            last.1 = last.1.max(end);
        } else {
            merged.push((start, end));
        }
    }
    merged
}

fn build_spans<'a>(
    text: &'a str,
    merged: &[(usize, usize)],
    base_style: Style,
    highlight_style: Style,
) -> Vec<Span<'a>> {
    let mut spans = Vec::with_capacity(merged.len() * 2 + 1);
    let mut cursor = 0;

    for &(start, end) in merged {
        if cursor < start
            && let Some(segment) = text.get(cursor..start)
        {
            spans.push(Span::styled(segment, base_style));
        }
        if let Some(segment) = text.get(start..end)
            && !segment.is_empty()
        {
            spans.push(Span::styled(segment, highlight_style));
        }
        cursor = end;
    }

    if cursor < text.len()
        && let Some(tail) = text.get(cursor..)
    {
        spans.push(Span::styled(tail, base_style));
    }

    if spans.is_empty() {
        spans.push(Span::styled(text, base_style));
    }
    spans
}

#[cfg(test)]
mod tests {
    use ratatui::{
        style::{Color, Modifier, Style},
        text::Span,
    };

    use super::highlight_spans;

    fn base() -> Style {
        Style::default().fg(Color::Reset)
    }

    fn hi() -> Style {
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD)
    }

    fn terms(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn empty_terms_and_no_match_return_single_base_span() {
        assert_eq!(
            highlight_spans("deploy prod", &[], base(), hi()),
            vec![Span::styled("deploy prod", base())]
        );
        assert_eq!(
            highlight_spans("deploy prod", &terms(&[""]), base(), hi()),
            vec![Span::styled("deploy prod", base())]
        );
        assert_eq!(
            highlight_spans("deploy prod", &terms(&["rollback"]), base(), hi()),
            vec![Span::styled("deploy prod", base())]
        );
        assert_eq!(
            highlight_spans("", &terms(&["deploy"]), base(), hi()),
            vec![Span::styled("", base())]
        );
    }

    #[test]
    fn ascii_case_insensitive_and_multiple_occurrences() {
        let spans = highlight_spans(
            "Deploy now, DEPLOY later!",
            &terms(&["deploy"]),
            base(),
            hi(),
        );
        assert_eq!(
            spans,
            vec![
                Span::styled("Deploy", hi()),
                Span::styled(" now, ", base()),
                Span::styled("DEPLOY", hi()),
                Span::styled(" later!", base()),
            ]
        );
    }

    #[test]
    fn merges_overlapping_and_adjacent_terms() {
        let spans = highlight_spans("foobar baz", &terms(&["foo", "bar", "ooba"]), base(), hi());
        assert_eq!(
            spans,
            vec![Span::styled("foobar", hi()), Span::styled(" baz", base()),]
        );

        let repeated = highlight_spans("aaaa", &terms(&["aa"]), base(), hi());
        assert_eq!(repeated, vec![Span::styled("aaaa", hi())]);
    }

    #[test]
    fn handles_accented_multibyte_and_emoji_text_safely() {
        let text = "🚀 Déploiement réussi à Genève!";
        let spans = highlight_spans(text, &terms(&["déploiement", "genève"]), base(), hi());
        assert_eq!(
            spans,
            vec![
                Span::styled("🚀 ", base()),
                Span::styled("Déploiement", hi()),
                Span::styled(" réussi à ", base()),
                Span::styled("Genève", hi()),
                Span::styled("!", base()),
            ]
        );
    }

    #[test]
    fn handles_unicode_case_fold_length_changes_without_panicking() {
        // 'İ' (U+0130, 2 bytes) lowercases to "i\u{0307}" (3 bytes)
        let turkish = "İstanbul deploy İZMİR";
        let spans = highlight_spans(turkish, &terms(&["i", "deploy"]), base(), hi());
        assert_eq!(
            spans,
            vec![
                Span::styled("İ", hi()),
                Span::styled("stanbul ", base()),
                Span::styled("deploy", hi()),
                Span::styled(" ", base()),
                Span::styled("İ", hi()),
                Span::styled("ZM", base()),
                Span::styled("İ", hi()),
                Span::styled("R", base()),
            ]
        );

        // 'ß' (U+00DF, 2 bytes) and Kelvin sign U+212A (3 bytes -> 'k', 1 byte)
        let kelvin = format!("{}elvin", '\u{212a}');
        let german = format!("Straße {kelvin}");
        let spans_de = highlight_spans(&german, &terms(&["ß", "kelvin"]), base(), hi());
        assert_eq!(
            spans_de,
            vec![
                Span::styled("Stra", base()),
                Span::styled("ß", hi()),
                Span::styled("e ", base()),
                Span::styled(kelvin.as_str(), hi()),
            ]
        );
    }
}
