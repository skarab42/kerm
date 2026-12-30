//! Centered tabbed Channel Info & Members modal overlay (`Ctrl+Alt+I`, `/info`, `/members`).

mod files_tab;
mod info_tab;
mod members_rows;
mod members_tab;

use kerm_chat_core::channel_info::ChannelInfoTab;
use kerm_tui::{Theme, render_modal_divider, render_modal_frame, truncate_to_width};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

pub(super) use self::members_rows::append_right_badge;
use self::{
    files_tab::render_files_tab, info_tab::render_info_tab, members_tab::render_members_tab,
};
use super::{
    help_bar::{FooterKey, ModalNavMode, render_footer_spec, render_nav_confirm_cancel_footer},
    move_channel::truncated_modal_title,
};
use crate::{
    format::sanitize_terminal_text,
    keymap::{ChatChannelInfoAction, ChatModalAction},
    state::{AppState, ChannelInfoConfirm, ChannelInfoModalState, channel_kind_glyph},
};

const MODAL_MAX_WIDTH: u16 = 90;
const MODAL_MAX_HEIGHT: u16 = 26;

/// Renders [`Overlay::ChannelInfo`](crate::state::Overlay::ChannelInfo) centered over `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &ChannelInfoModalState,
) {
    let width = area.width.saturating_sub(4).min(MODAL_MAX_WIDTH);
    let height = area.height.saturating_sub(2).min(MODAL_MAX_HEIGHT);
    let title = modal_title(state, modal, width, area.width);
    let frame_areas = render_modal_frame(frame, area, (width, height), &title, &state.theme);
    reset_modal_regions(state, frame_areas.outer);

    let confirm_height = u16::from(modal.pending_confirm.is_some());
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(3),
            Constraint::Length(confirm_height),
            Constraint::Length(1),
        ])
        .split(frame_areas.inner);

    render_tab_bar(frame, chunks[0], state, modal);
    render_modal_divider(frame, chunks[1], &state.theme);

    match modal.active_tab {
        ChannelInfoTab::Info => render_info_tab(frame, chunks[2], state, modal),
        ChannelInfoTab::Members => render_members_tab(frame, chunks[2], state, modal),
        ChannelInfoTab::Files => render_files_tab(frame, chunks[2], state, modal),
    }

    if let Some(confirm) = &modal.pending_confirm {
        render_confirm_banner(frame, chunks[3], confirm, &state.theme);
    }
    render_footer(frame, chunks[4], state, modal);
}

fn reset_modal_regions(state: &AppState, outer: Rect) {
    let mut regions = state.layout.get();
    regions.overlay_modal = outer;
    regions.overlay_list = Rect::default();
    regions.overlay_list_offset = 0;
    regions.channel_info_tabs = [Rect::default(); 3];
    regions.channel_info_filter = Rect::default();
    regions.channel_info_file_chips = [Rect::default(); 8];
    regions.modal_confirm_btn = Rect::default();
    regions.modal_cancel_btn = Rect::default();
    state.layout.set(regions);
}

fn modal_title(
    state: &AppState,
    modal: &ChannelInfoModalState,
    modal_width: u16,
    area_width: u16,
) -> String {
    let channel = state.channel_or_preview(modal.channel_id);
    let glyph = channel.map_or("#", |ch| channel_kind_glyph(ch.kind));
    let fallback = t!("channel_info.fallback_channel");
    let label = state
        .channel_entries
        .iter()
        .find(|entry| entry.channel.id == modal.channel_id)
        .map(|entry| entry.label.as_str())
        .or_else(|| {
            channel.map(|ch| {
                if ch.display_name.trim().is_empty() {
                    ch.name.as_str()
                } else {
                    ch.display_name.as_str()
                }
            })
        })
        .unwrap_or(&fallback);
    let safe_label = sanitize_terminal_text(label);
    let raw = t!(
        "channel_info.title",
        glyph = glyph,
        channel = safe_label.as_str()
    );
    truncated_modal_title(&raw, modal_width, area_width)
}

fn render_tab_bar(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &ChannelInfoModalState,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let labels = [
        format!(" {} ", t!("channel_info.tab_info")),
        counted_tab_label(
            modal.snapshot.as_ref().map(|s| s.stats.member_count),
            "channel_info.tab_members",
            "channel_info.tab_members_count",
        ),
        counted_tab_label(
            modal.snapshot.as_ref().map(|s| s.stats.files_count),
            "channel_info.tab_files",
            "channel_info.tab_files_count",
        ),
    ];
    record_tab_rects(state, area, &labels);

    let active = state.theme.badge_style(state.theme.accent);
    let inactive = Style::default().fg(state.theme.text_muted);
    let mut spans = Vec::with_capacity(5);
    for (idx, (&tab, label)) in ChannelInfoTab::ALL.iter().zip(labels).enumerate() {
        if idx > 0 {
            spans.push(Span::raw(" "));
        }
        let style = if modal.active_tab == tab {
            active
        } else {
            inactive
        };
        spans.push(Span::styled(label, style));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn counted_tab_label(count: Option<u64>, plain_key: &str, count_key: &str) -> String {
    count.map_or_else(
        || format!(" {} ", t!(plain_key)),
        |n| format!(" {} ", t!(count_key, count = n)),
    )
}

fn record_tab_rects(state: &AppState, area: Rect, labels: &[String; 3]) {
    let mut rects = [Rect::default(); 3];
    let mut x = area.x;
    for (idx, label) in labels.iter().enumerate() {
        if idx > 0 {
            x = x.saturating_add(1);
        }
        let w = u16::try_from(Span::raw(label.as_str()).width()).unwrap_or(u16::MAX);
        let clamped = w.min(area.right().saturating_sub(x));
        if clamped > 0 {
            rects[idx] = Rect::new(x, area.y, clamped, 1);
        }
        x = x.saturating_add(w);
    }
    let mut regions = state.layout.get();
    regions.channel_info_tabs = rects;
    state.layout.set(regions);
}

fn render_confirm_banner(
    frame: &mut Frame<'_>,
    area: Rect,
    confirm: &ChannelInfoConfirm,
    theme: &Theme,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let prompt = match confirm {
        ChannelInfoConfirm::RemoveMember { label, .. } => {
            let safe = sanitize_terminal_text(label);
            t!("channel_info.confirm_remove", user = safe.as_str()).into_owned()
        }
        ChannelInfoConfirm::CancelPendingGuest { email, .. } => {
            let safe = sanitize_terminal_text(email);
            t!("channel_info.confirm_cancel_guest", email = safe.as_str()).into_owned()
        }
    };
    let truncated = truncate_to_width(&prompt, usize::from(area.width).saturating_sub(2));
    let err_bold = Style::default()
        .fg(theme.error)
        .add_modifier(Modifier::BOLD);
    let line = Line::from(vec![
        Span::styled("▎ ", err_bold),
        Span::styled(truncated, err_bold),
    ]);
    frame.render_widget(Paragraph::new(line), area);
}

const FILES_FOOTER: &[(FooterKey, &str)] = &[
    (FooterKey::FilterLr, "channel_info.footer_filter"),
    (FooterKey::Confirm, "search.action_preview"),
    (
        FooterKey::Modal(ChatModalAction::FileOpen),
        "search.action_open",
    ),
    (
        FooterKey::ChannelInfo(ChatChannelInfoAction::FileSave),
        "channel_info.footer_save",
    ),
    (
        FooterKey::Modal(ChatModalAction::FileJumpToPost),
        "search.action_post",
    ),
    (FooterKey::Cancel, "help_modal.close"),
];

fn render_footer(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &ChannelInfoModalState,
) {
    if modal.add_member.is_some() && modal.pending_confirm.is_none() {
        render_nav_confirm_cancel_footer(
            frame,
            area,
            state,
            ModalNavMode::Filterable,
            (
                &t!("help.nav"),
                &t!("channel_info.footer_add"),
                &t!("channel_info.footer_back"),
            ),
        );
        return;
    }
    let spec: &[(FooterKey, &str)] = if modal.pending_confirm.is_some() {
        &[
            (
                FooterKey::ConfirmYesOrConfirm,
                "channel_info.footer_confirm",
            ),
            (FooterKey::ConfirmNoOrCancel, "switcher.cancel"),
        ]
    } else {
        match modal.active_tab {
            ChannelInfoTab::Info => &[
                (FooterKey::FocusNext, "channel_info.footer_tab"),
                (FooterKey::NavUd, "help.nav"),
                (FooterKey::Confirm, "sidebar_actions.confirm"),
                (FooterKey::Cancel, "help_modal.close"),
            ],
            ChannelInfoTab::Members => members_footer_spec(state, modal),
            ChannelInfoTab::Files => FILES_FOOTER,
        }
    };
    render_footer_spec(frame, area, state, spec);
}

fn members_footer_spec(
    state: &AppState,
    modal: &ChannelInfoModalState,
) -> &'static [(FooterKey, &'static str)] {
    if modal.filter_focused {
        return &[
            (FooterKey::FilterableNavUd, "help.nav"),
            (FooterKey::FilterableConfirm, "channel_info.footer_done"),
            (FooterKey::FilterableCancel, "channel_info.footer_clear"),
        ];
    }
    if state.can_manage_channel_members(modal.channel_id) {
        &[
            (FooterKey::FocusNext, "channel_info.footer_tab"),
            (
                FooterKey::ChannelInfo(ChatChannelInfoAction::MembersFilter),
                "channel_info.footer_filter",
            ),
            (
                FooterKey::ChannelInfo(ChatChannelInfoAction::MembersAdd),
                "channel_info.footer_add",
            ),
            (
                FooterKey::ChannelInfo(ChatChannelInfoAction::MembersToggleAdmin),
                "channel_info.footer_role",
            ),
            (
                FooterKey::ChannelInfo(ChatChannelInfoAction::MembersRemove),
                "channel_info.footer_remove",
            ),
            (FooterKey::Cancel, "help_modal.close"),
        ]
    } else {
        &[
            (FooterKey::FocusNext, "channel_info.footer_tab"),
            (
                FooterKey::ChannelInfo(ChatChannelInfoAction::MembersFilter),
                "channel_info.footer_filter",
            ),
            (FooterKey::Cancel, "help_modal.close"),
        ]
    }
}
