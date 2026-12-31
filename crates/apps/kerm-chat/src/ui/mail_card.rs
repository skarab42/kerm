//! Inline email attachment card rendering (`type == "mail_attachment"`).

use kerm_chat_api::models::post::{MailAttachmentInfo, Post};
use kerm_tui::{format_inline_text, wrap_styled_spans};
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::{linked_markdown::RenderedLines, message_item::Gutter};
use crate::{
    format::{format_scheduled_timestamp, sanitize_terminal_text},
    state::AppState,
};

struct MailCardCtx {
    prefix: [Span<'static>; 2],
    rail_color: Color,
    card_width: usize,
}

/// Appends an inline email attachment card for `post` (`post.is_mail_attachment() == true`) into
/// `lines`, positioned above any accompanying `post.message` Markdown body.
pub(super) fn append_mail_card(
    lines: &mut RenderedLines,
    post: &Post,
    gutter: Gutter,
    body_width: usize,
    state: &AppState,
) {
    let rail_color = if state.theme.monochrome {
        Color::Reset
    } else {
        state.theme.accent_secondary
    };
    let ctx = MailCardCtx {
        prefix: [
            Span::styled(gutter.glyph, Style::default().fg(gutter.color)),
            Span::styled("┃ ", Style::default().fg(rail_color)),
        ],
        rail_color,
        card_width: body_width.saturating_sub(2).max(8),
    };
    let info = post.mail_attachment();

    append_header_lines(lines, info.as_ref(), &ctx, state);
    if let Some(mail) = info.as_ref() {
        append_metadata_lines(lines, mail, &ctx, state);
    }
}

fn append_header_lines(
    lines: &mut RenderedLines,
    info: Option<&MailAttachmentInfo>,
    ctx: &MailCardCtx,
    state: &AppState,
) {
    let subject = info
        .and_then(|mail| mail.subject.as_deref())
        .map(format_inline_text)
        .filter(|text| !text.trim().is_empty())
        .unwrap_or_else(|| t!("messages.mail_label").into_owned());

    let icon_style = Style::default()
        .fg(ctx.rail_color)
        .add_modifier(Modifier::BOLD);
    let title_style = Style::default()
        .fg(state.theme.text)
        .add_modifier(Modifier::BOLD);
    let muted_style = Style::default().fg(state.theme.text_muted);

    let mut header_spans = vec![
        Span::styled("✉ ", icon_style),
        Span::styled(subject, title_style),
    ];
    if let Some(created_at_ms) = info.and_then(MailAttachmentInfo::created_at_ms) {
        let timestamp = format_scheduled_timestamp(created_at_ms);
        header_spans.push(Span::styled(format!(" · {timestamp}"), muted_style));
    }

    append_wrapped_spans(lines, &ctx.prefix, header_spans, ctx.card_width);
}

fn append_metadata_lines(
    lines: &mut RenderedLines,
    mail: &MailAttachmentInfo,
    ctx: &MailCardCtx,
    state: &AppState,
) {
    let muted_style = Style::default().fg(state.theme.text_muted);
    if let Some(from) = clean_address(mail.from.as_deref()) {
        let label = t!("messages.mail_from", from = from.as_str()).into_owned();
        append_wrapped_spans(
            lines,
            &ctx.prefix,
            vec![Span::styled(label, muted_style)],
            ctx.card_width,
        );
    }
    if let Some(to) = clean_address(mail.to.as_deref()) {
        let label = t!("messages.mail_to", to = to.as_str()).into_owned();
        append_wrapped_spans(
            lines,
            &ctx.prefix,
            vec![Span::styled(label, muted_style)],
            ctx.card_width,
        );
    }
}

fn clean_address(raw: Option<&str>) -> Option<String> {
    raw.map(sanitize_terminal_text)
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

fn append_wrapped_spans(
    lines: &mut RenderedLines,
    prefix: &[Span<'static>],
    spans: Vec<Span<'static>>,
    card_width: usize,
) {
    for row in wrap_styled_spans(spans, card_width) {
        let mut line_spans = prefix.to_vec();
        line_spans.extend(row);
        lines.push(Line::from(line_spans));
    }
}
