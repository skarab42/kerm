//! Two-line result row rendering and search-term snippet highlighting for the Search, Files &
//! Saved modal.

use kerm_chat_api::models::post::{FileInfo, Post};
use kerm_chat_core::search::{FileTypeFilter, extract_highlight_terms};
use kerm_tui::{Theme, format_date, format_inline_text, highlight_spans, truncate_to_width};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;
use uuid::Uuid;

use crate::{
    format::sanitize_terminal_text,
    i18n::format_byte_size,
    state::{AppState, SearchModalState, SearchTab},
    ui::{message_item::resolve_author, two_line_modal::render_two_line_modal_rows},
};

pub(super) fn render_post_rows(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &SearchModalState,
    visible: &[&Post],
) {
    render_two_line_modal_rows(
        frame,
        area,
        state,
        (visible, modal.selected),
        |lines, post, is_selected, width| {
            append_result_item(lines, post, (is_selected, width), (state, modal));
        },
    );
}

pub(super) fn render_file_rows(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &SearchModalState,
    visible: &[&FileInfo],
) {
    let terms = extract_highlight_terms(&modal.file_search.submitted_query, None);
    render_two_line_modal_rows(
        frame,
        area,
        state,
        (visible, modal.selected),
        |lines, file, is_selected, width| {
            append_file_item(lines, file, (is_selected, width), state, &terms);
        },
    );
}

fn append_result_item(
    out: &mut Vec<Line<'static>>,
    post: &Post,
    (selected, width): (bool, usize),
    (state, modal): (&AppState, &SearchModalState),
) {
    let theme = &state.theme;
    let channel = sanitize_terminal_text(&state.channel_display_target(post.channel_id));
    let author = resolve_author(post, state).name;
    let date = format_date(i64::try_from(post.create_at).unwrap_or(i64::MAX));
    let thread_cue = if post.root_id.is_some() { " ↳" } else { "" };

    let header_raw = if channel.is_empty() {
        format!("{author} · {date}{thread_cue}")
    } else {
        format!("{channel} · {author} · {date}{thread_cue}")
    };
    let header_text = truncate_to_width(&header_raw, width.saturating_sub(2));

    let raw_body = if post.message.trim().is_empty() {
        post.attachment_summary().unwrap_or_default()
    } else {
        post.message.clone()
    };
    let single_line = raw_body.split_whitespace().collect::<Vec<_>>().join(" ");
    let preview_text =
        truncate_to_width(&format_inline_text(&single_line), width.saturating_sub(4));

    let terms = match modal.tab {
        SearchTab::Search => extract_highlight_terms(
            &modal.submitted_query,
            modal.matches.get(&post.id).map(Vec::as_slice),
        ),
        SearchTab::Mentions => extract_highlight_terms(
            &modal.mentions.query,
            modal.mentions.matches.get(&post.id).map(Vec::as_slice),
        ),
        SearchTab::Files | SearchTab::Saved => Vec::new(),
    };

    out.push(build_header_line(header_text, selected, theme));
    out.push(build_preview_line(&preview_text, &terms, selected, theme));
}

fn build_header_line(header_text: String, selected: bool, theme: &Theme) -> Line<'static> {
    if selected {
        let sel = theme.selection_style().add_modifier(Modifier::BOLD);
        Line::from(vec![
            Span::styled("▎ ", sel),
            Span::styled(header_text, sel),
        ])
    } else {
        Line::from(vec![
            Span::raw("  "),
            Span::styled(header_text, Style::default().fg(theme.text_muted)),
        ])
    }
}

fn build_preview_line(
    preview_text: &str,
    terms: &[String],
    selected: bool,
    theme: &Theme,
) -> Line<'static> {
    let (prefix, base_style, hi_style) = preview_styles(selected, theme);
    let mut spans = vec![prefix];
    spans.extend(owned_highlight_spans(
        preview_text,
        terms,
        base_style,
        hi_style,
    ));
    Line::from(spans)
}

pub(in crate::ui) fn append_file_item(
    out: &mut Vec<Line<'static>>,
    file: &FileInfo,
    (selected, width): (bool, usize),
    state: &AppState,
    terms: &[String],
) {
    let theme = &state.theme;
    out.push(build_file_title_line(file, terms, (selected, width), theme));
    out.push(build_file_meta_line(file, (selected, width), state));
}

fn build_file_title_line(
    file: &FileInfo,
    terms: &[String],
    (selected, width): (bool, usize),
    theme: &Theme,
) -> Line<'static> {
    let icon = file_type_icon(file);
    let size_suffix = file
        .size
        .filter(|&s| s > 0)
        .map(|s| format!(" · {}", format_byte_size(s)));
    let ext_badge = file_extension_badge(file);
    let right_w = size_suffix.as_deref().map_or(0, |s| Span::raw(s).width())
        + ext_badge
            .as_deref()
            .map_or(0, |b| Span::raw(b).width().saturating_add(1));
    let name_budget = width
        .saturating_sub(2 + Span::raw(icon).width() + right_w)
        .max(6);
    let safe_name = truncate_to_width(&sanitize_terminal_text(&file.name), name_budget);

    let styles = file_title_styles(selected, theme);
    let mut spans = vec![styles.prefix, Span::styled(icon, styles.base)];
    spans.extend(owned_highlight_spans(
        &safe_name,
        terms,
        styles.base,
        styles.highlight,
    ));
    if let Some(suffix) = size_suffix {
        spans.push(Span::styled(suffix, styles.meta));
    }
    if let Some(badge) = ext_badge {
        spans.push(Span::styled(" ", styles.meta));
        spans.push(Span::styled(badge, styles.badge));
    }
    Line::from(spans)
}

struct FileTitleStyles {
    prefix: Span<'static>,
    base: Style,
    highlight: Style,
    meta: Style,
    badge: Style,
}

fn file_title_styles(selected: bool, theme: &Theme) -> FileTitleStyles {
    if selected {
        let sel = theme.selection_style();
        FileTitleStyles {
            prefix: Span::styled("▎ ", sel.add_modifier(Modifier::BOLD)),
            base: sel.add_modifier(Modifier::BOLD),
            highlight: sel.add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
            meta: sel,
            badge: sel.add_modifier(Modifier::BOLD),
        }
    } else {
        let highlight = if theme.monochrome {
            Style::default().add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
        } else {
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD)
        };
        FileTitleStyles {
            prefix: Span::raw("  "),
            base: Style::default().fg(theme.text),
            highlight,
            meta: Style::default().fg(theme.text_muted),
            badge: Style::default()
                .fg(theme.accent_secondary)
                .add_modifier(Modifier::BOLD),
        }
    }
}

fn build_file_meta_line(
    file: &FileInfo,
    (selected, width): (bool, usize),
    state: &AppState,
) -> Line<'static> {
    let mut parts = Vec::new();
    if let Some(ch_id) = file.channel_id {
        let channel = sanitize_terminal_text(&state.channel_display_target(ch_id));
        if !channel.is_empty() {
            parts.push(channel);
        }
    }
    if let Some(user_id) = file.user_id {
        parts.push(resolve_uploader_name(user_id, state));
    }
    if file.create_at > 0 {
        parts.push(format_date(
            i64::try_from(file.create_at).unwrap_or(i64::MAX),
        ));
    }
    let meta = truncate_to_width(&parts.join(" · "), width.saturating_sub(4));
    let theme = &state.theme;
    if selected {
        let sel = theme.selection_style();
        Line::from(vec![Span::styled("▎   ", sel), Span::styled(meta, sel)])
    } else {
        Line::from(vec![
            Span::raw("    "),
            Span::styled(meta, Style::default().fg(theme.text_muted)),
        ])
    }
}

fn resolve_uploader_name(user_id: Uuid, state: &AppState) -> String {
    if let Some(me) = &state.me
        && me.id == user_id
    {
        return sanitize_terminal_text(&me.username);
    }
    if let Some(user) = state.users.get(&user_id) {
        return sanitize_terminal_text(user.display_label());
    }
    t!("messages.unknown_author").into_owned()
}

fn file_extension_badge(file: &FileInfo) -> Option<String> {
    let raw = file
        .extension
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            std::path::Path::new(&file.name)
                .extension()
                .and_then(std::ffi::OsStr::to_str)
        })?;
    let clean = sanitize_terminal_text(raw)
        .trim_start_matches('.')
        .to_ascii_uppercase();
    (!clean.is_empty()).then(|| format!("[{clean}]"))
}

fn file_type_icon(file: &FileInfo) -> &'static str {
    if FileTypeFilter::Images.matches(file) {
        "🖼️ "
    } else if FileTypeFilter::Audio.matches(file) {
        "🎵 "
    } else if FileTypeFilter::Video.matches(file) {
        "🎬 "
    } else if FileTypeFilter::Code.matches(file) {
        "💻 "
    } else if FileTypeFilter::Spreadsheets.matches(file) {
        "📊 "
    } else if FileTypeFilter::Presentations.matches(file) {
        "📑 "
    } else if FileTypeFilter::Documents.matches(file) {
        "📄 "
    } else {
        "📎 "
    }
}

fn preview_styles(selected: bool, theme: &Theme) -> (Span<'static>, Style, Style) {
    if selected {
        let sel = theme.selection_style();
        (
            Span::styled("▎   ", sel),
            sel,
            sel.add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
        )
    } else {
        let hi = if theme.monochrome {
            Style::default().add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
        } else {
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD)
        };
        (Span::raw("    "), Style::default().fg(theme.text), hi)
    }
}

fn owned_highlight_spans(
    text: &str,
    terms: &[String],
    base_style: Style,
    hi_style: Style,
) -> Vec<Span<'static>> {
    highlight_spans(text, terms, base_style, hi_style)
        .into_iter()
        .map(|span| Span::styled(span.content.into_owned(), span.style))
        .collect()
}
