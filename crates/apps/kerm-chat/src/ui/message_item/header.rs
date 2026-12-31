//! Post author resolution, author header line construction, and semantic message badges.

use kerm_chat_api::models::post::{Post, PostPriorityLevel};
use kerm_chat_core::messages::{AuthorKind, resolve_author as core_resolve_author};
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::Gutter;
use crate::{format::sanitize_terminal_text, state::AppState};

#[expect(
    clippy::struct_excessive_bools,
    reason = "independent per-post author header badge flags"
)]
pub(super) struct AuthorHeader<'a> {
    pub(super) author: &'a str,
    pub(super) author_style: Style,
    pub(super) author_kind: AuthorKind,
    pub(super) time_str: &'a str,
    pub(super) priority: PostPriorityLevel,
    pub(super) is_edited: bool,
    pub(super) is_pinned: bool,
    pub(super) has_info_card: bool,
    pub(super) is_ephemeral: bool,
    pub(super) gutter: Gutter,
}

pub(super) fn build_author_header(info: &AuthorHeader<'_>, state: &AppState) -> Line<'static> {
    let mut header = vec![Span::styled(
        info.gutter.glyph,
        Style::default().fg(info.gutter.color),
    )];
    match info.author_kind {
        AuthorKind::System => header.push(build_system_badge(&state.theme)),
        AuthorKind::Bot => {
            header.push(Span::styled(info.author.to_owned(), info.author_style));
            header.push(Span::raw(" "));
            header.push(build_bot_badge(&state.theme));
        }
        AuthorKind::User => {
            header.push(Span::styled(info.author.to_owned(), info.author_style));
        }
    }
    header.push(Span::styled(
        format!("  {}", info.time_str),
        Style::default().fg(state.theme.text_muted),
    ));
    append_priority_badge(&mut header, info.priority, &state.theme);
    if info.is_edited {
        header.push(Span::styled(
            format!("  {}", t!("messages.edited")),
            Style::default().fg(state.theme.text_muted),
        ));
    }
    if info.is_pinned {
        header.push(Span::raw("  "));
        header.push(Span::styled(
            t!("messages.pinned_badge").into_owned(),
            pinned_badge_style(&state.theme),
        ));
    }
    if info.has_info_card {
        header.push(Span::raw("  "));
        header.push(Span::styled(
            t!("messages.info_card_badge").into_owned(),
            info_card_badge_style(&state.theme),
        ));
    }
    if info.is_ephemeral {
        header.push(Span::styled(
            format!("  {}", t!("messages.ephemeral_hint")),
            Style::default()
                .fg(state.theme.text_muted)
                .add_modifier(Modifier::ITALIC),
        ));
    }
    Line::from(header)
}

fn append_priority_badge(
    header: &mut Vec<Span<'static>>,
    priority: PostPriorityLevel,
    theme: &kerm_tui::Theme,
) {
    if let Some(badge) = build_priority_badge(priority, theme) {
        header.push(Span::raw("  "));
        header.push(badge);
    }
}

/// Builds the canonical `NO_COLOR`-safe pill span for `Important` or `Urgent` priority,
/// returning `None` for `Standard`.
pub(in crate::ui) fn build_priority_badge(
    priority: PostPriorityLevel,
    theme: &kerm_tui::Theme,
) -> Option<Span<'static>> {
    let (label, color) = match priority {
        PostPriorityLevel::Standard => return None,
        PostPriorityLevel::Important => (t!("messages.priority_important"), theme.status_away),
        PostPriorityLevel::Urgent => (t!("messages.priority_urgent"), theme.error),
    };
    Some(build_pill_badge(&label, color, theme))
}

pub(super) fn pinned_badge_style(theme: &kerm_tui::Theme) -> Style {
    let base = Style::default()
        .fg(theme.accent_secondary)
        .add_modifier(Modifier::BOLD);
    if theme.monochrome {
        base.add_modifier(Modifier::UNDERLINED)
    } else {
        base
    }
}

pub(super) fn info_card_badge_style(theme: &kerm_tui::Theme) -> Style {
    let base = Style::default().fg(theme.accent_secondary);
    if theme.monochrome {
        base.add_modifier(Modifier::BOLD)
    } else {
        base
    }
}

fn build_pill_badge(label: &str, color: Color, theme: &kerm_tui::Theme) -> Span<'static> {
    Span::styled(format!(" {label} "), theme.badge_style(color))
}

pub(in crate::ui) fn build_bot_badge(theme: &kerm_tui::Theme) -> Span<'static> {
    build_pill_badge(&t!("messages.bot_badge"), theme.accent_secondary, theme)
}

pub(in crate::ui) fn build_system_badge(theme: &kerm_tui::Theme) -> Span<'static> {
    build_pill_badge(&t!("messages.system_badge"), theme.text_muted, theme)
}

pub(in crate::ui) struct ResolvedAuthor {
    pub(in crate::ui) name: String,
    pub(in crate::ui) kind: AuthorKind,
}

pub(in crate::ui) fn resolve_author(post: &Post, state: &AppState) -> ResolvedAuthor {
    let resolved = core_resolve_author(post, state.me.as_ref(), &state.users);
    let raw_name = resolved.name.unwrap_or_else(|| match resolved.kind {
        AuthorKind::System => t!("messages.system_author").into_owned(),
        AuthorKind::User | AuthorKind::Bot => t!("messages.unknown_author").into_owned(),
    });
    ResolvedAuthor {
        name: sanitize_terminal_text(&raw_name),
        kind: resolved.kind,
    }
}
