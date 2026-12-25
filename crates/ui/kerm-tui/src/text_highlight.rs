//! Ratatui [`Span`] adapter over [`kerm_app::find_highlight_ranges`].

pub use kerm_app::find_highlight_ranges;
use ratatui::{style::Style, text::Span};

/// Splits `text` into styled [`Span`]s, applying `highlight_style` to every case-insensitive
/// occurrence of any non-empty term in `terms` and `base_style` everywhere else.
///
/// Overlapping or adjacent matches across terms are merged into a single highlighted span.
/// Range computation is delegated to [`find_highlight_ranges`].
///
/// When `terms` is empty or produces no matches, returns `vec![Span::styled(text, base_style)]`.
#[must_use]
pub fn highlight_spans<'a>(
    text: &'a str,
    terms: &[String],
    base_style: Style,
    highlight_style: Style,
) -> Vec<Span<'a>> {
    let ranges = find_highlight_ranges(text, terms);
    if ranges.is_empty() {
        return vec![Span::styled(text, base_style)];
    }

    let mut spans = Vec::with_capacity(ranges.len() * 2 + 1);
    let mut cursor = 0;

    for range in ranges {
        let end = range.end;
        if cursor < range.start
            && let Some(segment) = text.get(cursor..range.start)
        {
            spans.push(Span::styled(segment, base_style));
        }
        if let Some(segment) = text.get(range)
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
    fn no_match_returns_single_base_span() {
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
    fn maps_merged_ranges_into_alternating_styled_spans() {
        let spans = highlight_spans(
            "🚀 Deploy now, DEPLOY later!",
            &terms(&["deploy"]),
            base(),
            hi(),
        );
        assert_eq!(
            spans,
            vec![
                Span::styled("🚀 ", base()),
                Span::styled("Deploy", hi()),
                Span::styled(" now, ", base()),
                Span::styled("DEPLOY", hi()),
                Span::styled(" later!", base()),
            ]
        );
    }
}
