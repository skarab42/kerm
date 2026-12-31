//! Mattermost/Slack-style webhook attachment card rendering (`Post.props["attachments"]`).

use kerm_chat_api::models::post::{AttachmentField, MessageAttachment};
use kerm_chat_core::{
    attachments::attachment_image_url,
    messages::{AttachmentColor, parse_attachment_color as core_parse_attachment_color},
};
use kerm_tui::{Theme, format_inline_text, wrap_styled_spans};
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};

use super::{
    linked_markdown::RenderedLines,
    message_item::{BodyLayout, Gutter, append_prefixed_markdown},
};
use crate::{format::sanitize_terminal_text, state::AppState};

/// Minimum card width required to render two `short: true` fields side-by-side.
const SHORT_FIELD_PAIR_MIN_WIDTH: usize = 32;
/// Fixed horizontal gap between paired `short: true` field columns.
const SHORT_FIELD_GAP: usize = 4;

/// Appends rendered webhook attachment cards for `attachments` into `lines`.
pub(super) fn append_webhook_attachments(
    lines: &mut RenderedLines,
    attachments: &[MessageAttachment],
    gutter: Gutter,
    layout: BodyLayout,
    state: &AppState,
) {
    for attachment in attachments {
        append_single_attachment(lines, attachment, gutter, layout, state);
    }
}

fn append_single_attachment(
    lines: &mut RenderedLines,
    attachment: &MessageAttachment,
    gutter: Gutter,
    layout: BodyLayout,
    state: &AppState,
) {
    let gutter_span = Span::styled(gutter.glyph, Style::default().fg(gutter.color));
    let bar_color = parse_attachment_color(attachment.color.as_deref(), &state.theme);
    let card_prefix = [
        gutter_span.clone(),
        Span::styled("┃ ", Style::default().fg(bar_color)),
    ];
    let card_layout = layout.sub_width(2);
    let card_width = card_layout.width;
    let has_image = attachment_image_url(attachment).is_some();

    if !attachment.has_rich_content() {
        if let Some(fallback) = non_empty(attachment.fallback.as_deref()) {
            append_prefixed_markdown(lines, &card_prefix, fallback, card_layout, state);
        }
        if has_image {
            let style = Style::default().fg(state.theme.text_muted);
            append_wrapped_text(lines, &card_prefix, "🖼️", style, card_width);
        }
        return;
    }

    if let Some(pretext) = non_empty(attachment.pretext.as_deref()) {
        append_prefixed_markdown(lines, &[gutter_span], pretext, layout, state);
    }
    if let Some(author) = non_empty(attachment.author_name.as_deref()) {
        let clean = sanitize_terminal_text(author);
        let style = Style::default().fg(state.theme.text_muted);
        append_wrapped_text(lines, &card_prefix, &clean, style, card_width);
    }
    if let Some(title) = non_empty(attachment.title.as_deref()) {
        let clean = format_inline_text(title);
        let style = Style::default()
            .fg(state.theme.text)
            .add_modifier(Modifier::BOLD);
        append_wrapped_text(lines, &card_prefix, &clean, style, card_width);
    }
    if let Some(text) = non_empty(attachment.text.as_deref()) {
        append_prefixed_markdown(lines, &card_prefix, text, card_layout, state);
    }
    append_fields(lines, &card_prefix, &attachment.fields, card_layout, state);
    if let Some(footer_text) = build_footer_text(non_empty(attachment.footer.as_deref()), has_image)
    {
        let style = Style::default().fg(state.theme.text_muted);
        append_wrapped_text(lines, &card_prefix, &footer_text, style, card_width);
    }
}

fn build_footer_text(footer: Option<&str>, has_image: bool) -> Option<String> {
    let clean = footer.map(format_inline_text);
    match (clean, has_image) {
        (Some(text), true) => Some(format!("{text} · 🖼️")),
        (Some(text), false) => Some(text),
        (None, true) => Some("🖼️".to_owned()),
        (None, false) => None,
    }
}

fn append_wrapped_text(
    out: &mut RenderedLines,
    prefix: &[Span<'static>],
    text: &str,
    style: Style,
    max_width: usize,
) {
    for wrapped in wrap_styled_spans(vec![Span::styled(text.to_owned(), style)], max_width) {
        let mut spans = prefix.to_vec();
        spans.extend(wrapped);
        out.push(Line::from(spans));
    }
}

fn append_fields(
    out: &mut RenderedLines,
    prefix: &[Span<'static>],
    fields: &[AttachmentField],
    card_layout: BodyLayout,
    state: &AppState,
) {
    let theme = &state.theme;
    let card_width = card_layout.width;
    let visible: Vec<&AttachmentField> = fields.iter().filter(|f| f.has_content()).collect();
    let left_col_w = compute_short_left_col_width(&visible, card_width, theme);
    let mut idx = 0;
    while idx < visible.len() {
        let field = visible[idx];
        if field.short
            && let Some(next) = visible.get(idx + 1).copied().filter(|f| f.short)
            && let Some(pair_spans) =
                build_short_pair_row(field, next, (card_width, left_col_w), theme)
        {
            let mut spans = prefix.to_vec();
            spans.extend(pair_spans);
            out.push(Line::from(spans));
            idx += 2;
            continue;
        }
        append_single_field(out, prefix, field, card_layout, state);
        idx += 1;
    }
}

fn compute_short_left_col_width(
    visible: &[&AttachmentField],
    card_width: usize,
    theme: &Theme,
) -> usize {
    if card_width < SHORT_FIELD_PAIR_MIN_WIDTH {
        return 0;
    }
    let max_col = (card_width - SHORT_FIELD_GAP) / 2;
    let mut left_col_w = 0_usize;
    let mut idx = 0;
    while idx < visible.len() {
        if visible[idx].short
            && let Some(next) = visible.get(idx + 1).copied().filter(|f| f.short)
        {
            let left_w: usize = format_inline_field(visible[idx], theme)
                .iter()
                .map(Span::width)
                .sum();
            let right_w: usize = format_inline_field(next, theme)
                .iter()
                .map(Span::width)
                .sum();
            if left_w <= max_col && right_w <= max_col {
                left_col_w = left_col_w.max(left_w);
                idx += 2;
                continue;
            }
        }
        idx += 1;
    }
    left_col_w
}

fn build_short_pair_row(
    left: &AttachmentField,
    right: &AttachmentField,
    layout: (usize, usize),
    theme: &Theme,
) -> Option<Vec<Span<'static>>> {
    let (card_width, left_col_w) = layout;
    if card_width < SHORT_FIELD_PAIR_MIN_WIDTH {
        return None;
    }
    let max_col = (card_width - SHORT_FIELD_GAP) / 2;
    let left_spans = format_inline_field(left, theme);
    let right_spans = format_inline_field(right, theme);
    let left_w: usize = left_spans.iter().map(Span::width).sum();
    let right_w: usize = right_spans.iter().map(Span::width).sum();
    if left_w > max_col || right_w > max_col {
        return None;
    }
    let pad = left_col_w.saturating_sub(left_w) + SHORT_FIELD_GAP;
    let mut row = left_spans;
    row.push(Span::raw(" ".repeat(pad)));
    row.extend(right_spans);
    Some(row)
}

fn append_single_field(
    out: &mut RenderedLines,
    prefix: &[Span<'static>],
    field: &AttachmentField,
    card_layout: BodyLayout,
    state: &AppState,
) {
    let theme = &state.theme;
    let card_width = card_layout.width;
    if field.short {
        for wrapped in wrap_styled_spans(format_inline_field(field, theme), card_width) {
            let mut spans = prefix.to_vec();
            spans.extend(wrapped);
            out.push(Line::from(spans));
        }
        return;
    }
    if let Some(title) = non_empty(field.title.as_deref()) {
        let clean = format_inline_text(title);
        let style = Style::default().fg(theme.text).add_modifier(Modifier::BOLD);
        append_wrapped_text(out, prefix, &clean, style, card_width);
    }
    if let Some(value) = non_empty(field.value.as_deref()) {
        append_prefixed_markdown(out, prefix, value, card_layout, state);
    }
}

fn format_inline_field(field: &AttachmentField, theme: &Theme) -> Vec<Span<'static>> {
    let title = non_empty(field.title.as_deref()).map(format_inline_text);
    let value = non_empty(field.value.as_deref()).map(format_inline_text);
    let bold = Style::default().fg(theme.text).add_modifier(Modifier::BOLD);
    let normal = Style::default().fg(theme.text);
    match (title, value) {
        (Some(t), Some(v)) => vec![
            Span::styled(format!("{t}: "), bold),
            Span::styled(v, normal),
        ],
        (Some(t), None) => vec![Span::styled(t, bold)],
        (None, Some(v)) => vec![Span::styled(v, normal)],
        (None, None) => Vec::new(),
    }
}

/// Maps a parsed [`AttachmentColor`] onto `theme`'s Ratatui [`Color`] palette (or `Color::Reset`
/// in monochrome mode).
pub(super) fn parse_attachment_color(raw: Option<&str>, theme: &Theme) -> Color {
    if theme.monochrome {
        return Color::Reset;
    }
    match core_parse_attachment_color(raw) {
        AttachmentColor::Good => theme.status_online,
        AttachmentColor::Warning => theme.status_away,
        AttachmentColor::Danger => theme.error,
        AttachmentColor::Rgb(rgb) => Color::Rgb(rgb.r, rgb.g, rgb.b),
        AttachmentColor::Default => theme.accent_secondary,
    }
}

fn non_empty(raw: Option<&str>) -> Option<&str> {
    raw.map(str::trim).filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::models::post::{AttachmentField, MessageAttachment};
    use kerm_tui::{Theme, ThemePreset};
    use ratatui::{style::Color, text::Line};

    use super::{append_webhook_attachments, parse_attachment_color};
    use crate::{
        state::AppState,
        ui::{
            linked_markdown::RenderedLines,
            message_item::{BodyLayout, Gutter},
        },
    };

    const fn test_layout(width: usize) -> BodyLayout {
        BodyLayout {
            width,
            scroll_x: 0,
            active_scrollbar: false,
            compact_viewport: false,
        }
    }

    #[test]
    fn parse_attachment_color_handles_hex_named_invalid_and_monochrome() {
        let theme = Theme::from_preset(ThemePreset::Kerm);
        assert_eq!(
            parse_attachment_color(Some("#D63232"), &theme),
            Color::Rgb(0xD6, 0x32, 0x32)
        );
        assert_eq!(
            parse_attachment_color(Some("#0f8"), &theme),
            Color::Rgb(0x00, 0xFF, 0x88)
        );
        assert_eq!(
            parse_attachment_color(Some("GOOD"), &theme),
            theme.status_online
        );
        assert_eq!(
            parse_attachment_color(Some("#good"), &theme),
            theme.status_online
        );
        assert_eq!(
            parse_attachment_color(Some("#GOOD"), &theme),
            theme.status_online
        );
        assert_eq!(
            parse_attachment_color(Some("warning"), &theme),
            theme.status_away
        );
        assert_eq!(
            parse_attachment_color(Some("#warning"), &theme),
            theme.status_away
        );
        assert_eq!(parse_attachment_color(Some("danger"), &theme), theme.error);
        assert_eq!(parse_attachment_color(Some("#danger"), &theme), theme.error);
        assert_eq!(
            parse_attachment_color(Some("not-a-color"), &theme),
            theme.accent_secondary
        );
        assert_eq!(parse_attachment_color(None, &theme), theme.accent_secondary);

        let mono = Theme::monochrome();
        assert_eq!(parse_attachment_color(Some("#D63232"), &mono), Color::Reset);
        assert_eq!(parse_attachment_color(Some("danger"), &mono), Color::Reset);
    }

    #[test]
    fn rich_attachment_suppresses_fallback_and_wraps_markdown_inside_accent_bar() {
        let state = AppState::new(ThemePreset::Kerm);
        let gutter = Gutter {
            glyph: "  ▎ ",
            color: Color::White,
        };
        let rich = MessageAttachment {
            fallback: Some("HIDDEN_FALLBACK".to_owned()),
            color: Some("#D63232".to_owned()),
            pretext: Some("Top pretext".to_owned()),
            title: Some("Alert title".to_owned()),
            text: Some("Long **markdown** body that wraps across multiple narrow lines".to_owned()),
            fields: vec![
                AttachmentField {
                    title: Some("Env".to_owned()),
                    value: Some("prod".to_owned()),
                    short: true,
                },
                AttachmentField {
                    title: Some("Host".to_owned()),
                    value: Some("web-01".to_owned()),
                    short: true,
                },
            ],
            ..MessageAttachment::default()
        };
        let mut out = RenderedLines::default();
        append_webhook_attachments(&mut out, &[rich], gutter, test_layout(36), &state);
        let lines = out.lines;

        let rendered: String = lines
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(rendered.contains("Top pretext"));
        assert!(rendered.contains("Alert title"));
        assert!(rendered.contains("markdown"));
        assert!(rendered.contains("Env: prod"));
        assert!(rendered.contains("Host: web-01"));
        assert!(!rendered.contains("HIDDEN_FALLBACK"));
        // Pretext renders above the `┃ ` bar, while card body lines carry the colored bar.
        assert!(lines[0].spans.iter().all(|s| s.content != "┃ "));
        assert!(
            lines[1..]
                .iter()
                .all(|line| line.spans.iter().any(|s| s.content == "┃ "))
        );
    }

    #[test]
    fn fallback_only_attachment_renders_fallback_text_sanitized() {
        let state = AppState::new(ThemePreset::Kerm);
        let gutter = Gutter {
            glyph: "  ▎ ",
            color: Color::White,
        };
        let fallback_only = MessageAttachment {
            fallback: Some("Plain \x1b[31mfallback\x1b[0m summary".to_owned()),
            ..MessageAttachment::default()
        };
        let mut out = RenderedLines::default();
        append_webhook_attachments(&mut out, &[fallback_only], gutter, test_layout(60), &state);

        let rendered: String = out
            .lines
            .iter()
            .flat_map(|line| line.spans.iter().map(|s| s.content.as_ref()))
            .collect();
        assert!(rendered.contains("Plain fallback summary"));
        assert!(!rendered.contains('\x1b'));
    }

    #[test]
    fn empty_message_with_attachment_omits_blank_body_line_and_preserves_grouped_edited_tag()
    -> Result<(), serde_json::Error> {
        use kerm_chat_api::models::post::Post;

        use crate::ui::message_item::{PostRenderOptions, append_post_lines};

        let state = AppState::new(ThemePreset::Kerm);
        let post: Post = serde_json::from_value(serde_json::json!({
            "id": uuid::Uuid::from_u128(50),
            "channel_id": uuid::Uuid::from_u128(51),
            "user_id": uuid::Uuid::from_u128(52),
            "message": "   ",
            "create_at": 1_700_000_000_000_u64,
            "edit_at": 1_700_000_010_000_u64,
            "props": { "attachments": [{ "title": "Webhook card" }] }
        }))?;
        let base_opts = PostRenderOptions {
            grouped: false,
            selected: false,
            max_width: 80,
            compact_viewport: false,
            show_reply_badge: false,
            scroll_x: 0,
            transcript_expanded: false,
        };

        let mut ungrouped = RenderedLines::default();
        append_post_lines(&mut ungrouped, &post, base_opts, &state);
        assert_eq!(ungrouped.lines.len(), 2);
        let card_row: String = ungrouped.lines[1]
            .spans
            .iter()
            .map(|s| s.content.as_ref())
            .collect();
        assert!(card_row.contains("Webhook card"));

        let mut grouped = RenderedLines::default();
        let grouped_opts = PostRenderOptions {
            grouped: true,
            ..base_opts
        };
        append_post_lines(&mut grouped, &post, grouped_opts, &state);
        let grouped_text: String = grouped
            .lines
            .iter()
            .flat_map(|line| line.spans.iter().map(|s| s.content.as_ref()))
            .collect();
        assert!(grouped_text.contains("(edited)") || grouped_text.contains("(édité)"));
        assert!(grouped_text.contains("Webhook card"));
        Ok(())
    }

    #[test]
    fn image_only_attachment_renders_image_badge_and_ignores_non_http_image() {
        let state = AppState::new(ThemePreset::Kerm);
        let gutter = Gutter {
            glyph: "  ▎ ",
            color: Color::White,
        };
        let image_only = MessageAttachment {
            image_url: Some("https://grafana.example.com/panel.png".to_owned()),
            ..MessageAttachment::default()
        };
        let mut lines = RenderedLines::default();
        append_webhook_attachments(&mut lines, &[image_only], gutter, test_layout(60), &state);
        let rendered: String = lines
            .lines
            .iter()
            .flat_map(|line| line.spans.iter().map(|s| s.content.as_ref()))
            .collect();
        assert!(rendered.contains("🖼️"));

        let with_footer = MessageAttachment {
            footer: Some("Grafana".to_owned()),
            thumb_url: Some("https://grafana.example.com/thumb.png".to_owned()),
            ..MessageAttachment::default()
        };
        let mut footer_lines = RenderedLines::default();
        append_webhook_attachments(
            &mut footer_lines,
            &[with_footer],
            gutter,
            test_layout(60),
            &state,
        );
        let footer_text: String = footer_lines
            .lines
            .iter()
            .flat_map(|line| line.spans.iter().map(|s| s.content.as_ref()))
            .collect();
        assert!(footer_text.contains("Grafana · 🖼️"));

        let invalid_image = MessageAttachment {
            image_url: Some("javascript:alert(1)".to_owned()),
            ..MessageAttachment::default()
        };
        let mut empty_lines = RenderedLines::default();
        append_webhook_attachments(
            &mut empty_lines,
            &[invalid_image],
            gutter,
            test_layout(60),
            &state,
        );
        assert_eq!(empty_lines.lines, Vec::<Line<'static>>::new());
    }

    #[test]
    fn short_field_pairs_use_compact_table_alignment_on_wide_terminals() {
        let state = AppState::new(ThemePreset::Kerm);
        let gutter = Gutter {
            glyph: "  ▎ ",
            color: Color::White,
        };
        let short_field = |title: &str, value: &str| AttachmentField {
            title: Some(title.to_owned()),
            value: Some(value.to_owned()),
            short: true,
        };
        let attachment = MessageAttachment {
            fields: vec![
                short_field("Env", "prod"),
                short_field("Severity", "critical"),
                short_field("Cluster", "eu-west-1"),
                short_field("Host", "web-01"),
            ],
            ..MessageAttachment::default()
        };
        let mut out = RenderedLines::default();
        append_webhook_attachments(&mut out, &[attachment], gutter, test_layout(140), &state);
        let lines = out.lines;
        assert_eq!(lines.len(), 2);

        let row0: String = lines[0].spans.iter().map(|s| s.content.as_ref()).collect();
        let row1: String = lines[1].spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(row1.contains("Cluster: eu-west-1    Host: web-01"));
        assert!(!row1.contains("     Host"));
        assert_eq!(row0.find("Severity"), row1.find("Host"));
    }
}
