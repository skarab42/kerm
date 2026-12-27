//! Row formatting helpers for the Channel Info `Members` tab and Add Member candidate list.

use kerm_chat_api::models::{
    channel::{ChannelGroup, PendingGuestInvite},
    user::User,
};
use kerm_chat_core::channel_info::ChannelMemberEntry;
use kerm_tui::{Theme, truncate_to_width};
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use crate::{
    format::sanitize_terminal_text,
    state::{AppState, ChannelInfoModalState, ChannelMembersDisplayRow, MembersSectionKind},
    ui::presence_dot,
};

pub(super) fn render_display_row(
    row: ChannelMembersDisplayRow<'_>,
    selected: bool,
    width: usize,
    state: &AppState,
    modal: &ChannelInfoModalState,
) -> Line<'static> {
    let theme = &state.theme;
    match row {
        ChannelMembersDisplayRow::Spacer => Line::raw(""),
        ChannelMembersDisplayRow::SectionHeader(kind, count) => {
            let heading = match kind {
                MembersSectionKind::Admins => {
                    t!("channel_info.section_admins", count = count).into_owned()
                }
                MembersSectionKind::Teams => {
                    t!("channel_info.section_teams", count = count).into_owned()
                }
                MembersSectionKind::Members => {
                    t!("channel_info.section_members", count = count).into_owned()
                }
                MembersSectionKind::PendingInvitations => {
                    t!("channel_info.section_pending", count = count).into_owned()
                }
            };
            Line::from(Span::styled(
                truncate_to_width(&heading, width),
                Style::default()
                    .fg(theme.accent_secondary)
                    .add_modifier(Modifier::BOLD),
            ))
        }
        ChannelMembersDisplayRow::Member(entry) => render_member_row(entry, selected, width, state),
        ChannelMembersDisplayRow::Group(group) => render_group_row(group, selected, width, theme),
        ChannelMembersDisplayRow::PendingGuest(invite) => {
            render_pending_guest_row(invite, selected, width, theme)
        }
        ChannelMembersDisplayRow::LoadMore => render_load_more_row(selected, state, modal),
    }
}

pub(super) fn render_candidate_row(
    user: &User,
    selected: bool,
    width: usize,
    state: &AppState,
) -> Line<'static> {
    let display = sanitize_terminal_text(user.display_label());
    let handle = sanitize_terminal_text(&user.username);
    let handle_opt =
        (!handle.is_empty() && !handle.eq_ignore_ascii_case(&display)).then_some(handle.as_str());
    Line::from(build_user_presence_spans(
        user.id,
        (&display, handle_opt),
        width,
        selected,
        state,
    ))
}

fn render_member_row(
    entry: &ChannelMemberEntry,
    selected: bool,
    width: usize,
    state: &AppState,
) -> Line<'static> {
    let theme = &state.theme;
    let badge = if entry.is_admin() {
        let style = if theme.monochrome {
            Style::default().add_modifier(Modifier::BOLD)
        } else {
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD)
        };
        Some((t!("channel_info.badge_admin").into_owned(), style))
    } else if entry.is_guest {
        Some((
            t!("channel_info.badge_guest").into_owned(),
            Style::default().fg(theme.accent_secondary),
        ))
    } else {
        None
    };

    let display = sanitize_terminal_text(&entry.display_label());
    let handle = entry
        .username()
        .map(sanitize_terminal_text)
        .filter(|u| !u.is_empty() && !u.eq_ignore_ascii_case(&display));
    let badge_w = badge
        .as_ref()
        .map_or(0, |(text, _)| Span::raw(text.as_str()).width() + 1);
    let mut spans = build_user_presence_spans(
        entry.user_id(),
        (&display, handle.as_deref()),
        width.saturating_sub(badge_w),
        selected,
        state,
    );
    append_right_badge(&mut spans, badge, width, selected, theme);
    Line::from(spans)
}

fn build_user_presence_spans(
    user_id: uuid::Uuid,
    (display, handle): (&str, Option<&str>),
    max_width: usize,
    selected: bool,
    state: &AppState,
) -> Vec<Span<'static>> {
    let theme = &state.theme;
    let marker = if selected { "▸ " } else { "  " };
    let styles = member_row_styles(selected, theme);
    let (dot, dot_color) = presence_dot(state.statuses.get(&user_id), theme);
    let prefix_w = Span::raw(marker).width() + Span::raw(dot).width() + 1;
    let mut spans = vec![
        Span::styled(marker.to_owned(), styles.0),
        Span::styled(dot.to_owned(), Style::default().fg(dot_color)),
        Span::styled(" ".to_owned(), styles.0),
    ];
    append_name_and_handle(
        &mut spans,
        display,
        handle,
        max_width.saturating_sub(prefix_w),
        styles,
    );
    spans
}

fn render_group_row(
    group: &ChannelGroup,
    selected: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let marker = if selected { "▸ " } else { "  " };
    let styles = member_row_styles(selected, theme);
    let (base_style, muted_style) = styles;
    let name = if group.display_name.trim().is_empty() {
        sanitize_terminal_text(&group.name)
    } else {
        sanitize_terminal_text(&group.display_name)
    };
    let handle = sanitize_terminal_text(&group.name);
    let count_badge = (group.member_count > 0).then(|| {
        (
            t!(
                "channel_info.group_members_count",
                count = group.member_count
            )
            .into_owned(),
            muted_style,
        )
    });
    let badge_w = count_badge
        .as_ref()
        .map_or(0, |(text, _)| Span::raw(text.as_str()).width() + 1);
    let budget = width.saturating_sub(Span::raw(marker).width() + badge_w);

    let mut spans = vec![Span::styled(marker.to_owned(), base_style)];
    let handle_opt =
        (!handle.is_empty() && !handle.eq_ignore_ascii_case(&name)).then_some(handle.as_str());
    append_name_and_handle(&mut spans, &name, handle_opt, budget, styles);
    append_right_badge(&mut spans, count_badge, width, selected, theme);
    Line::from(spans)
}

fn render_pending_guest_row(
    invite: &PendingGuestInvite,
    selected: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let marker = if selected { "▸ " } else { "  " };
    let (base_style, _) = member_row_styles(selected, theme);
    let badge = Some((
        format!(" {} ", t!("channel_info.badge_pending")),
        Style::default()
            .fg(theme.accent_secondary)
            .add_modifier(Modifier::ITALIC),
    ));
    let badge_w = badge
        .as_ref()
        .map_or(0, |(text, _)| Span::raw(text.as_str()).width() + 1);
    let email = sanitize_terminal_text(&invite.email);
    let truncated = truncate_to_width(
        &email,
        width.saturating_sub(Span::raw(marker).width() + badge_w),
    );

    let mut spans = vec![
        Span::styled(marker.to_owned(), base_style),
        Span::styled(truncated, base_style),
    ];
    append_right_badge(&mut spans, badge, width, selected, theme);
    Line::from(spans)
}

fn render_load_more_row(
    selected: bool,
    state: &AppState,
    modal: &ChannelInfoModalState,
) -> Line<'static> {
    let theme = &state.theme;
    let style = if selected {
        theme.selection_style().add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.accent_secondary)
    };
    let text = if modal.loading_more {
        format!(
            "  {} {}",
            state.spinner_glyph(),
            t!("channel_info.loading_more")
        )
    } else {
        format!("  ▾ {}", t!("channel_info.load_more"))
    };
    Line::from(Span::styled(text, style))
}

fn append_name_and_handle(
    spans: &mut Vec<Span<'static>>,
    display: &str,
    handle: Option<&str>,
    budget: usize,
    (base_style, muted_style): (Style, Style),
) {
    let name = truncate_to_width(display, budget);
    let name_w = Span::raw(&name).width();
    spans.push(Span::styled(name, base_style));
    if let Some(username) = handle {
        let remaining = budget.saturating_sub(name_w);
        if remaining > 3 {
            let suffix = format!(" @{username}");
            spans.push(Span::styled(
                truncate_to_width(&suffix, remaining),
                muted_style,
            ));
        }
    }
}

/// Appends a right-aligned styled badge span to `spans`, padding with selection-styled spaces.
pub(in crate::ui) fn append_right_badge(
    spans: &mut Vec<Span<'static>>,
    badge: Option<(String, Style)>,
    width: usize,
    selected: bool,
    theme: &Theme,
) {
    let Some((badge_text, badge_style)) = badge else {
        return;
    };
    let used: usize = spans.iter().map(Span::width).sum();
    let badge_w = Span::raw(badge_text.as_str()).width();
    let gap = width.saturating_sub(used + badge_w);
    let gap_style = if selected {
        theme.selection_style()
    } else {
        Style::default()
    };
    if gap > 0 {
        spans.push(Span::styled(" ".repeat(gap), gap_style));
    }
    spans.push(Span::styled(badge_text, badge_style));
}

fn member_row_styles(selected: bool, theme: &Theme) -> (Style, Style) {
    let sel = theme.selection_style();
    if selected {
        (sel.add_modifier(Modifier::BOLD), sel)
    } else {
        (
            Style::default().fg(theme.text),
            Style::default().fg(theme.text_muted),
        )
    }
}
