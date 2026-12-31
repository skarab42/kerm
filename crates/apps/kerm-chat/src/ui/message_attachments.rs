//! Post extras rendering: file attachment placeholders, `OpenGraph` embed cards, and reaction pills.

use kerm_chat_api::models::post::{FileInfo, Post, PostEmbed};
use kerm_chat_core::attachments::{ParsedEmbed, is_image_file, parse_embed};
use kerm_tui::{format_inline_text, resolve_shortcode_glyph};
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::{
    inline_images::append_inline_images,
    linked_markdown::RenderedLines,
    message_item::{BodyLayout, Gutter},
    permalink_card::append_permalink_embeds,
    sidebar::truncate_to_width,
    voice_card::append_voice_card,
    webhook_attachments::append_webhook_attachments,
};
use crate::{format::sanitize_terminal_text, state::AppState};

/// Appends voice cards, webhook attachment cards, file attachment placeholders, and `OpenGraph`
/// embed cards.
pub(super) fn append_attachments(
    lines: &mut RenderedLines,
    post: &Post,
    gutter: Gutter,
    (layout, transcript_expanded): (BodyLayout, bool),
    state: &AppState,
) {
    if post.is_voice() {
        append_voice_card(
            lines,
            post,
            gutter,
            (layout.width, transcript_expanded),
            state,
        );
    }
    let webhook_attachments = post.message_attachments();
    append_webhook_attachments(lines, &webhook_attachments, gutter, layout, state);
    let permalinks = post.permalink_embeds();
    append_permalink_embeds(lines, &permalinks, gutter, layout.width, state);
    if let Some(metadata) = &post.metadata {
        let skip_primary_voice = post.voice_file().is_some();
        for (idx, file) in metadata.files.iter().enumerate() {
            if skip_primary_voice && idx == 0 {
                continue;
            }
            let size_suffix = file
                .size
                .filter(|&s| s > 0)
                .map(|s| format!(" · {}", crate::i18n::format_byte_size(s)));
            let suffix_w = size_suffix.as_deref().map_or(0, |s| Span::raw(s).width());
            let label_max = layout.width.saturating_sub(suffix_w).max(8);
            let label = truncate_to_width(&format_file_placeholder(file), label_max);
            let mut spans = vec![
                Span::styled(gutter.glyph, Style::default().fg(gutter.color)),
                Span::styled(label, Style::default().fg(state.theme.accent_secondary)),
            ];
            if let Some(suffix) = size_suffix {
                spans.push(Span::styled(
                    suffix,
                    Style::default().fg(state.theme.text_muted),
                ));
            }
            lines.push(Line::from(spans));
        }
        let embed_expanded = state.media_collapse.is_embed_expanded(post.id);
        append_embeds(
            lines,
            &metadata.embeds,
            gutter,
            (layout.width, embed_expanded),
            state,
        );
    }
    append_inline_images(lines, post, gutter, layout, state);
}

fn append_embeds(
    lines: &mut RenderedLines,
    embeds: &[PostEmbed],
    gutter: Gutter,
    (body_width, expanded): (usize, bool),
    state: &AppState,
) {
    let card_width = body_width.saturating_sub(2).max(8);
    let collapsed_width = body_width.saturating_sub(4).max(8);
    for embed in embeds {
        if embed.kind == "permalink" {
            continue;
        }
        let parsed: ParsedEmbed = parse_embed(embed);
        let title = parsed
            .title
            .as_deref()
            .map(format_inline_text)
            .filter(|s| !s.trim().is_empty());
        let Some(title) = title else {
            continue;
        };
        if !expanded {
            let short_title = truncate_to_width(&title, collapsed_width);
            lines.push(Line::from(vec![
                Span::styled(gutter.glyph, Style::default().fg(gutter.color)),
                Span::styled(
                    format!("┃ ▸ {short_title}"),
                    Style::default().fg(state.theme.text_muted),
                ),
            ]));
            continue;
        }
        append_expanded_embed(lines, (&title, &parsed), gutter, card_width, state);
    }
}

fn append_expanded_embed(
    lines: &mut RenderedLines,
    (title, parsed): (&str, &ParsedEmbed),
    gutter: Gutter,
    card_width: usize,
    state: &AppState,
) {
    let site = parsed
        .site_name
        .as_deref()
        .map(format_inline_text)
        .filter(|s| !s.trim().is_empty());
    let has_thumb = parsed.thumbnail_url.is_some();

    let short_title = truncate_to_width(title, card_width);
    lines.push(Line::from(vec![
        Span::styled(gutter.glyph, Style::default().fg(gutter.color)),
        Span::styled("┃ ", Style::default().fg(state.theme.accent_secondary)),
        Span::styled(
            short_title,
            Style::default()
                .fg(state.theme.text)
                .add_modifier(Modifier::BOLD),
        ),
    ]));
    if site.is_some() || has_thumb {
        let mut meta_parts = Vec::new();
        if let Some(site_name) = site {
            meta_parts.push(site_name);
        }
        if has_thumb {
            meta_parts.push("🖼️".to_owned());
        }
        let meta = truncate_to_width(&meta_parts.join(" · "), card_width);
        lines.push(Line::from(vec![
            Span::styled(gutter.glyph, Style::default().fg(gutter.color)),
            Span::styled("┃ ", Style::default().fg(state.theme.accent_secondary)),
            Span::styled(meta, Style::default().fg(state.theme.text_muted)),
        ]));
    }
}

/// Appends the acknowledgement status/action footer row when `post` requests acknowledgements or
/// already carries acknowledgements.
pub(super) fn append_acknowledgements(
    lines: &mut RenderedLines,
    post: &Post,
    bar_glyph: &'static str,
    bar_color: Color,
    state: &AppState,
) {
    let acks = post.acknowledgements();
    if !post.requests_acknowledgement() && acks.is_empty() {
        return;
    }
    let me_id = state.me.as_ref().map(|m| m.id);
    let is_author = me_id == Some(post.user_id);
    let acked_by_me = me_id.is_some_and(|id| acks.iter().any(|a| a.user_id == id));
    let (label, style) = acknowledgement_label_and_style(
        acks.len(),
        (is_author, acked_by_me, post.requests_acknowledgement()),
        &state.theme,
    );

    lines.push(Line::from(vec![
        Span::styled(bar_glyph, Style::default().fg(bar_color)),
        Span::styled(label, style),
    ]));
}

fn acknowledgement_label_and_style(
    count: usize,
    (is_author, acked_by_me, requested_ack): (bool, bool, bool),
    theme: &kerm_tui::Theme,
) -> (String, Style) {
    match (is_author, acked_by_me, requested_ack, count) {
        (true, _, _, 0) => (
            t!("messages.ack_waiting").into_owned(),
            Style::default().fg(theme.text_muted),
        ),
        (true, _, _, n) | (false, false, false, n) => (
            t!("messages.ack_count", count = n).into_owned(),
            Style::default().fg(theme.status_online),
        ),
        (false, true, _, n) => (
            t!("messages.ack_acknowledged_count", count = n).into_owned(),
            Style::default()
                .fg(theme.status_online)
                .add_modifier(Modifier::BOLD),
        ),
        (false, false, true, 0) => (
            t!("messages.ack_prompt").into_owned(),
            Style::default().fg(theme.accent),
        ),
        (false, false, true, n) => (
            t!("messages.ack_prompt_count", count = n).into_owned(),
            Style::default().fg(theme.accent),
        ),
    }
}

/// Appends grouped emoji reaction pills for `post`.
pub(super) fn append_reactions(
    lines: &mut RenderedLines,
    post: &Post,
    bar_glyph: &'static str,
    bar_color: Color,
    state: &AppState,
) {
    let Some(metadata) = &post.metadata else {
        return;
    };
    if metadata.reactions.is_empty() {
        return;
    }
    let me_id = state.me.as_ref().map(|m| m.id);
    let grouped = kerm_chat_core::reactions::aggregate_reactions(&metadata.reactions, me_id);

    let mut spans = vec![Span::styled(bar_glyph, Style::default().fg(bar_color))];
    for (idx, summary) in grouped.into_iter().enumerate() {
        if idx > 0 {
            spans.push(Span::raw("  "));
        }
        let glyph = resolve_shortcode_glyph(summary.emoji_name);
        let style = if summary.reacted_by_me {
            Style::default()
                .fg(state.theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(state.theme.text_muted)
        };
        spans.push(Span::styled(format!("{glyph} {}", summary.count), style));
    }
    lines.push(Line::from(spans));
}

fn format_file_placeholder(file: &FileInfo) -> String {
    let safe_name = sanitize_terminal_text(&file.name);
    if is_image_file(file) {
        t!("messages.attachment_image", name = safe_name.as_str()).into_owned()
    } else {
        t!("messages.attachment_file", name = safe_name.as_str()).into_owned()
    }
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::models::post::{FileInfo, Post};
    use kerm_chat_core::attachments::{extract_embed_thumbnail, post_has_previewable};
    use kerm_tui::theme::ThemePreset;
    use ratatui::style::Color;

    use super::{append_attachments, format_file_placeholder};
    use crate::{
        state::AppState,
        ui::{
            linked_markdown::RenderedLines,
            message_item::{BodyLayout, Gutter},
        },
    };

    fn sample_file(name: &str, mime_type: Option<&str>) -> FileInfo {
        FileInfo {
            id: "file-1".to_owned(),
            name: name.to_owned(),
            extension: None,
            size: Some(128),
            mime_type: mime_type.map(str::to_owned),
            has_preview_image: false,
            width: None,
            height: None,
            duration: None,
            transcript: None,
            post_id: None,
            channel_id: None,
            user_id: None,
            create_at: 0,
        }
    }

    #[test]
    fn format_file_placeholder_delegates_image_detection_to_attachments() {
        let _locale = crate::i18n::TestLocaleGuard::set("en");
        let ext_only_image = sample_file("screenshot.PNG", None);
        let mime_image = sample_file("blob", Some("image/jpeg"));
        let generic_file = sample_file("report.pdf", Some("application/pdf"));

        assert_eq!(
            format_file_placeholder(&ext_only_image),
            rust_i18n::t!("messages.attachment_image", name = "screenshot.PNG").into_owned()
        );
        assert_eq!(
            format_file_placeholder(&mime_image),
            rust_i18n::t!("messages.attachment_image", name = "blob").into_owned()
        );
        assert_eq!(
            format_file_placeholder(&generic_file),
            rust_i18n::t!("messages.attachment_file", name = "report.pdf").into_owned()
        );
    }

    #[test]
    fn non_http_embed_thumbnail_is_not_previewable_or_badged() -> Result<(), serde_json::Error> {
        let post: Post = serde_json::from_value(serde_json::json!({
            "id": uuid::Uuid::from_u128(10),
            "channel_id": uuid::Uuid::from_u128(20),
            "user_id": uuid::Uuid::from_u128(30),
            "message": "https://example.com",
            "create_at": 1_700_000_000_000_u64,
            "metadata": {
                "embeds": [{
                    "type": "opengraph",
                    "url": "https://example.com",
                    "data": {
                        "title": "Example",
                        "images": [{ "url": "javascript:alert(1)" }]
                    }
                }]
            }
        }))?;

        assert_eq!(extract_embed_thumbnail(&post), None);
        assert!(!post_has_previewable(&post));

        let state = AppState::new(ThemePreset::Kerm);
        let gutter = Gutter {
            glyph: "  ▎ ",
            color: Color::White,
        };
        let mut rendered_lines = RenderedLines::default();
        let layout = BodyLayout {
            width: 80,
            scroll_x: 0,
            active_scrollbar: false,
            compact_viewport: false,
        };
        append_attachments(&mut rendered_lines, &post, gutter, (layout, false), &state);

        let rendered: String = rendered_lines
            .lines
            .iter()
            .flat_map(|line| line.spans.iter().map(|span| span.content.as_ref()))
            .collect();
        assert!(rendered.contains("Example"));
        assert!(!rendered.contains('🖼'));
        Ok(())
    }

    #[test]
    fn opengraph_embed_renders_compact_muted_row_when_collapsed() -> Result<(), serde_json::Error> {
        let post_id = uuid::Uuid::from_u128(42);
        let post: Post = serde_json::from_value(serde_json::json!({
            "id": post_id,
            "channel_id": uuid::Uuid::from_u128(20),
            "user_id": uuid::Uuid::from_u128(30),
            "message": "https://example.com",
            "create_at": 1_700_000_000_000_u64,
            "metadata": {
                "embeds": [{
                    "type": "opengraph",
                    "url": "https://example.com",
                    "data": {
                        "title": "Rust \x1b[31mRelease\x1b[0m Notes",
                        "site_name": "rust-lang.org",
                        "images": [{ "url": "https://rust-lang.org/og.png" }]
                    }
                }]
            }
        }))?;

        let mut state = AppState::new(ThemePreset::Kerm);
        let gutter = Gutter {
            glyph: "  ▎ ",
            color: Color::White,
        };
        let layout = BodyLayout {
            width: 80,
            scroll_x: 0,
            active_scrollbar: false,
            compact_viewport: false,
        };

        // Expanded renders title + metadata row (2 lines).
        let mut expanded = RenderedLines::default();
        append_attachments(&mut expanded, &post, gutter, (layout, false), &state);
        assert_eq!(expanded.lines.len(), 2);

        // Collapsed renders a single sanitized `┃ ▸ <title>` row in text_muted.
        state.media_collapse.toggle_embed(post_id);
        let mut collapsed = RenderedLines::default();
        append_attachments(&mut collapsed, &post, gutter, (layout, false), &state);
        assert_eq!(collapsed.lines.len(), 1);
        let text: String = collapsed.lines[0]
            .spans
            .iter()
            .map(|s| s.content.as_ref())
            .collect();
        assert!(text.contains("┃ ▸ Rust Release Notes"));
        assert!(!text.contains('\x1b'));
        assert!(!text.contains("rust-lang.org"));
        assert_eq!(
            collapsed.lines[0].spans[1].style.fg,
            Some(state.theme.text_muted)
        );
        Ok(())
    }
}
