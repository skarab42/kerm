//! Inline voice message card rendering (audio header, automatic transcript, and expand/collapse).

use kerm_chat_api::models::post::{FileInfo, Post};
use kerm_chat_core::messages::{
    VoiceTranscriptState, format_voice_duration, resolve_voice_transcript, voice_duration_secs,
};
use kerm_tui::{truncate_to_width, wrap_styled_spans};
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::{linked_markdown::RenderedLines, message_item::Gutter};
use crate::{format::sanitize_multiline_text, keymap::ChatMessagesAction, state::AppState};

/// Appends an inline voice message card for `post` (`post.is_voice() == true`) into `lines`.
pub(super) fn append_voice_card(
    lines: &mut RenderedLines,
    post: &Post,
    gutter: Gutter,
    (body_width, transcript_expanded): (usize, bool),
    state: &AppState,
) {
    let rail_color = if state.theme.monochrome {
        Color::Reset
    } else {
        state.theme.accent_secondary
    };
    let prefix = [
        Span::styled(gutter.glyph, Style::default().fg(gutter.color)),
        Span::styled("┃ ", Style::default().fg(rail_color)),
    ];
    let card_width = body_width.saturating_sub(2).max(8);
    let voice_file = post.voice_file();

    lines.push(build_header_line(
        voice_file, &prefix, rail_color, card_width, state,
    ));

    if let Some(file) = voice_file {
        append_transcript_body(
            lines,
            file,
            &prefix,
            (card_width, transcript_expanded),
            state,
        );
    }
}

fn build_header_line(
    file: Option<&FileInfo>,
    prefix: &[Span<'static>],
    rail_color: Color,
    card_width: usize,
    state: &AppState,
) -> Line<'static> {
    let title = format!("▶ {}", t!("messages.voice_label"));
    let meta = format_voice_meta(file);
    let hint = format_play_hint(file.is_some(), state);
    let title_style = Style::default().fg(rail_color).add_modifier(Modifier::BOLD);
    let muted_style = Style::default().fg(state.theme.text_muted);

    let title_w = Span::raw(&title).width();
    let meta_w = Span::raw(&meta).width();
    let hint_w = Span::raw(&hint).width();

    let mut spans = prefix.to_vec();
    if title_w + meta_w + hint_w <= card_width {
        spans.push(Span::styled(title, title_style));
        if !meta.is_empty() {
            spans.push(Span::styled(meta, muted_style));
        }
        if !hint.is_empty() {
            spans.push(Span::styled(hint, muted_style));
        }
    } else if title_w + meta_w <= card_width {
        spans.push(Span::styled(title, title_style));
        if !meta.is_empty() {
            spans.push(Span::styled(meta, muted_style));
        }
    } else if title_w <= card_width {
        spans.push(Span::styled(title, title_style));
        let rem = card_width.saturating_sub(title_w);
        if !meta.is_empty() && rem >= 4 {
            spans.push(Span::styled(truncate_to_width(&meta, rem), muted_style));
        }
    } else {
        spans.push(Span::styled(
            truncate_to_width(&title, card_width),
            title_style,
        ));
    }
    Line::from(spans)
}

fn format_voice_meta(file: Option<&FileInfo>) -> String {
    let Some(file) = file else {
        return String::new();
    };
    let mut parts = Vec::new();
    if let Some(secs) = voice_duration_secs(file) {
        parts.push(format_voice_duration(secs));
    }
    if let Some(size) = file.size.filter(|&s| s > 0) {
        parts.push(crate::i18n::format_byte_size(size));
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!(" · {}", parts.join(" · "))
    }
}

fn format_play_hint(has_file: bool, state: &AppState) -> String {
    if !has_file {
        return String::new();
    }
    let Some(open_key) = state
        .keymap
        .messages
        .primary_key(ChatMessagesAction::OpenMedia)
    else {
        return String::new();
    };
    format!("  [{open_key}] {}", t!("messages.voice_play_hint"))
}

fn append_transcript_body(
    lines: &mut RenderedLines,
    file: &FileInfo,
    prefix: &[Span<'static>],
    (card_width, transcript_expanded): (usize, bool),
    state: &AppState,
) {
    let muted_style = Style::default().fg(state.theme.text_muted);
    match resolve_voice_transcript(file) {
        VoiceTranscriptState::Pending => {
            let label = format!("⋯ {}", t!("messages.voice_transcribing"));
            push_prefixed_span(
                lines,
                prefix,
                Span::styled(truncate_to_width(&label, card_width), muted_style),
            );
        }
        VoiceTranscriptState::Empty => {}
        VoiceTranscriptState::Ready {
            full_text,
            preview,
            truncated,
        } => {
            let raw = if transcript_expanded {
                &full_text
            } else {
                &preview
            };
            let text_style = Style::default().fg(state.theme.text);
            append_wrapped_transcript(lines, prefix, raw, card_width, text_style);
            if truncated {
                let toggle = format_toggle_label(transcript_expanded, state);
                push_prefixed_span(
                    lines,
                    prefix,
                    Span::styled(truncate_to_width(&toggle, card_width), muted_style),
                );
            }
        }
    }
}

fn append_wrapped_transcript(
    lines: &mut RenderedLines,
    prefix: &[Span<'static>],
    raw: &str,
    card_width: usize,
    style: Style,
) {
    let sanitized = sanitize_multiline_text(raw);
    for segment in sanitized.split('\n') {
        if segment.is_empty() {
            lines.push(Line::from(prefix.to_vec()));
            continue;
        }
        for row in wrap_styled_spans(vec![Span::styled(segment.to_owned(), style)], card_width) {
            let mut spans = prefix.to_vec();
            spans.extend(row);
            lines.push(Line::from(spans));
        }
    }
}

fn format_toggle_label(expanded: bool, state: &AppState) -> String {
    let (glyph, label) = if expanded {
        ("▾", t!("messages.voice_show_less"))
    } else {
        ("▸", t!("messages.voice_show_more"))
    };
    state
        .keymap
        .messages
        .primary_key(ChatMessagesAction::ToggleTranscript)
        .map_or_else(
            || format!("{glyph} {label}"),
            |key| format!("{glyph} {label} [{key}]"),
        )
}

fn push_prefixed_span(lines: &mut RenderedLines, prefix: &[Span<'static>], span: Span<'static>) {
    let mut spans = prefix.to_vec();
    spans.push(span);
    lines.push(Line::from(spans));
}
