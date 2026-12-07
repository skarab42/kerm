//! Post extras rendering: file attachment placeholders, `OpenGraph` embed cards, and reaction pills.

use kerm_chat_api::models::post::{FileInfo, Post, PostEmbed};
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::{message_item::Gutter, sidebar::truncate_to_width};
use crate::{format::sanitize_terminal_text, state::AppState};

/// Appends file attachment placeholders and `OpenGraph` embed cards for `post`.
pub(super) fn append_attachments(
    lines: &mut Vec<Line<'static>>,
    post: &Post,
    gutter: Gutter,
    body_width: usize,
    state: &AppState,
) {
    let Some(metadata) = &post.metadata else {
        return;
    };
    for file in &metadata.files {
        let size_suffix = file
            .size
            .filter(|&s| s > 0)
            .map(|s| format!(" · {}", crate::attachments::format_byte_size(s)));
        let suffix_w = size_suffix.as_deref().map_or(0, |s| Span::raw(s).width());
        let label_max = body_width.saturating_sub(suffix_w).max(8);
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
    append_embeds(lines, &metadata.embeds, gutter, body_width, state);
}

fn append_embeds(
    lines: &mut Vec<Line<'static>>,
    embeds: &[PostEmbed],
    gutter: Gutter,
    body_width: usize,
    state: &AppState,
) {
    let card_width = body_width.saturating_sub(2).max(8);
    for embed in embeds {
        let title = embed
            .data
            .get("title")
            .and_then(serde_json::Value::as_str)
            .map(sanitize_terminal_text)
            .filter(|s| !s.trim().is_empty());
        let Some(title) = title else {
            continue;
        };
        let site = embed
            .data
            .get("site_name")
            .and_then(serde_json::Value::as_str)
            .map(sanitize_terminal_text)
            .filter(|s| !s.trim().is_empty());
        let has_thumb = embed
            .data
            .get("images")
            .and_then(serde_json::Value::as_array)
            .is_some_and(|arr| !arr.is_empty());

        let short_title = truncate_to_width(&title, card_width);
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
                meta_parts.push("🖼".to_owned());
            }
            let meta = truncate_to_width(&meta_parts.join(" · "), card_width);
            lines.push(Line::from(vec![
                Span::styled(gutter.glyph, Style::default().fg(gutter.color)),
                Span::styled("┃ ", Style::default().fg(state.theme.accent_secondary)),
                Span::styled(meta, Style::default().fg(state.theme.text_muted)),
            ]));
        }
    }
}

/// Appends grouped emoji reaction pills for `post`.
pub(super) fn append_reactions(
    lines: &mut Vec<Line<'static>>,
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
    let mut grouped: Vec<(&str, usize, bool)> = Vec::new();
    for react in &metadata.reactions {
        let is_me = me_id == Some(react.user_id);
        if let Some(slot) = grouped.iter_mut().find(|(n, _, _)| *n == react.emoji_name) {
            slot.1 += 1;
            slot.2 |= is_me;
        } else {
            grouped.push((react.emoji_name.as_str(), 1, is_me));
        }
    }

    let mut spans = vec![Span::styled(bar_glyph, Style::default().fg(bar_color))];
    for (idx, (name, count, is_me)) in grouped.into_iter().enumerate() {
        if idx > 0 {
            spans.push(Span::raw("  "));
        }
        let glyph = emojis::get_by_shortcode(name).map_or_else(
            || format!(":{}:", sanitize_terminal_text(name)),
            |e| sanitize_terminal_text(e.as_str()),
        );
        let style = if is_me {
            Style::default()
                .fg(state.theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(state.theme.text_muted)
        };
        spans.push(Span::styled(format!("{glyph}  {count}"), style));
    }
    lines.push(Line::from(spans));
}

fn format_file_placeholder(file: &FileInfo) -> String {
    let safe_name = sanitize_terminal_text(&file.name);
    let is_image = file
        .mime_type
        .as_deref()
        .is_some_and(|mime| mime.starts_with("image/"));
    if is_image {
        t!("messages.attachment_image", name = safe_name.as_str()).into_owned()
    } else {
        t!("messages.attachment_file", name = safe_name.as_str()).into_owned()
    }
}
