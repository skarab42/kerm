use ratatui::{
    style::{Color, Modifier, Style},
    text::Span,
};

use super::{
    linked_spans_width, render_inline_hscrollbar, slice_linked_spans_horizontal,
    slice_styled_spans_horizontal,
};
use crate::{LinkedSpan, Theme, ThemePreset};

fn linked(text: &str, style: Style, url: Option<&str>) -> LinkedSpan {
    LinkedSpan {
        span: Span::styled(text.to_owned(), style),
        link_url: url.map(str::to_owned),
    }
}

fn joined_linked(spans: &[LinkedSpan]) -> String {
    spans.iter().map(|s| s.span.content.as_ref()).collect()
}

#[test]
fn slice_ascii_preserves_styles_and_links() {
    let bold = Style::new().add_modifier(Modifier::BOLD);
    let link = Style::new()
        .fg(Color::Cyan)
        .add_modifier(Modifier::UNDERLINED);
    let input = vec![
        linked("Hello ", bold, None),
        linked("Ratatui", link, Some("https://ratatui.rs")),
        linked(" world!", Style::default(), None),
    ];

    let sliced = slice_linked_spans_horizontal(&input, 4, 11);
    assert_eq!(joined_linked(&sliced), "o Ratatui w");
    assert_eq!(linked_spans_width(&sliced), 11);
    assert_eq!(sliced.len(), 3);
    assert_eq!(sliced[0].span.style, bold);
    assert_eq!(sliced[0].link_url, None);
    assert_eq!(sliced[1].span.style, link);
    assert_eq!(sliced[1].link_url.as_deref(), Some("https://ratatui.rs"));
    assert_eq!(sliced[2].span.content.as_ref(), " w");
    assert_eq!(sliced[2].link_url, None);
}

#[test]
fn slice_double_width_cjk_and_emoji_straddling_edges_replaces_with_space() {
    let accent = Style::new().fg(Color::Yellow);
    let input = vec![linked("A中👍🏽B", accent, None)];
    // Columns: A(0..1), 中(1..3), 👍🏽(3..5), B(5..6)

    let right_split = slice_linked_spans_horizontal(&input, 0, 2);
    assert_eq!(joined_linked(&right_split), "A ");
    assert_eq!(linked_spans_width(&right_split), 2);
    assert_eq!(right_split[0].span.style, accent);

    let left_split = slice_linked_spans_horizontal(&input, 2, 3);
    assert_eq!(joined_linked(&left_split), " 👍🏽");
    assert_eq!(linked_spans_width(&left_split), 3);

    let both_split = slice_linked_spans_horizontal(&input, 2, 2);
    assert_eq!(joined_linked(&both_split), "  ");
    assert_eq!(linked_spans_width(&both_split), 2);

    let exact_middle = slice_linked_spans_horizontal(&input, 1, 4);
    assert_eq!(joined_linked(&exact_middle), "中👍🏽");
    assert_eq!(linked_spans_width(&exact_middle), 4);
}

#[test]
fn slice_out_of_range_and_zero_width_returns_empty() {
    let input = vec![linked("short", Style::default(), None)];
    assert_eq!(slice_linked_spans_horizontal(&input, 10, 5), Vec::new());
    assert_eq!(slice_linked_spans_horizontal(&input, 0, 0), Vec::new());
    assert_eq!(
        slice_styled_spans_horizontal(&[Span::raw("short")], 10, 5),
        Vec::new()
    );
    assert_eq!(
        slice_styled_spans_horizontal(&[Span::raw("short")], 0, 0),
        Vec::new()
    );
}

#[test]
fn slice_styled_spans_matches_window_width() {
    let red = Style::new().fg(Color::Red);
    let spans = vec![Span::styled("│ col1 │ col2 │", red)];
    let sliced = slice_styled_spans_horizontal(&spans, 2, 8);
    assert_eq!(sliced.len(), 1);
    assert_eq!(sliced[0].content.as_ref(), "col1 │ c");
    assert_eq!(sliced[0].style, red);
}

#[test]
fn inline_hscrollbar_fits_exact_width_and_moves_thumb() {
    let theme = Theme::from_preset(ThemePreset::Charm);
    let at_start = render_inline_hscrollbar(20, 0, 40, true, &theme);
    assert_eq!(at_start.width(), 20);
    let start_str: String = at_start.spans.iter().map(|s| s.content.as_ref()).collect();
    assert!(start_str.starts_with("◀ █"));
    assert!(start_str.ends_with("░ ▶"));

    let at_end = render_inline_hscrollbar(20, 40, 40, false, &theme);
    assert_eq!(at_end.width(), 20);
    let end_str: String = at_end.spans.iter().map(|s| s.content.as_ref()).collect();
    assert!(end_str.starts_with("◀ ░"));
    assert!(end_str.ends_with("█ ▶"));

    assert_eq!(
        render_inline_hscrollbar(4, 0, 10, true, &theme).spans,
        Vec::new()
    );
}

#[test]
fn inline_hscrollbar_monochrome_emits_zero_colors() {
    let mono = Theme::monochrome();
    let line = render_inline_hscrollbar(16, 5, 20, true, &mono);
    assert_eq!(line.width(), 16);
    for span in &line.spans {
        assert!(
            span.style.fg.is_none() || span.style.fg == Some(Color::Reset),
            "unexpected monochrome fg: {:?}",
            span.style
        );
        assert!(
            span.style.bg.is_none() || span.style.bg == Some(Color::Reset),
            "unexpected monochrome bg: {:?}",
            span.style
        );
    }
}
