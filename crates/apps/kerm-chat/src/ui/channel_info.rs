//! Centered tabbed Channel Info & Members modal overlay (`Ctrl+Alt+I`, `/info`, `/members`).

mod files_tab;
mod info_tab;
mod members_rows;
mod members_tab;

use kerm_chat_api::models::user::CurrentUser;
use kerm_chat_core::channel_info::{ChannelInfoTab, can_manage_channel_members};
use kerm_tui::{Theme, render_horizontal_divider, render_modal_frame, truncate_to_width};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use self::{
    files_tab::render_files_tab, info_tab::render_info_tab, members_tab::render_members_tab,
};
use super::{move_channel::truncated_modal_title, render_modal_footer};
use crate::{
    format::sanitize_terminal_text,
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
    render_horizontal_divider(frame, chunks[1], &state.theme, false);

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

fn render_footer(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &ChannelInfoModalState,
) {
    let entries: &[(&str, &str)] = if modal.pending_confirm.is_some() {
        &[
            ("y/↵", "channel_info.footer_confirm"),
            ("n/Esc", "switcher.cancel"),
        ]
    } else if modal.add_member.is_some() {
        &[
            ("↑/↓", "help.nav"),
            ("↵", "channel_info.footer_add"),
            ("Esc", "channel_info.footer_back"),
        ]
    } else {
        match modal.active_tab {
            ChannelInfoTab::Info => &[
                ("Tab", "channel_info.footer_tab"),
                ("↑/↓", "help.nav"),
                ("↵", "sidebar_actions.confirm"),
                ("Esc", "help_modal.close"),
            ],
            ChannelInfoTab::Members => members_footer_entries(state, modal),
            ChannelInfoTab::Files => &[
                ("Alt+←/→", "channel_info.footer_filter"),
                ("↵", "search.action_preview"),
                ("Ctrl+O", "search.action_open"),
                ("s", "channel_info.footer_save"),
                ("Ctrl+G", "search.action_post"),
                ("Esc", "help_modal.close"),
            ],
        }
    };
    let owned: Vec<(&str, String)> = entries
        .iter()
        .map(|&(key, i18n)| (key, t!(i18n).into_owned()))
        .collect();
    let refs: Vec<(&str, &str)> = owned.iter().map(|(k, v)| (*k, v.as_str())).collect();
    render_modal_footer(frame, area, &refs, state);
}

fn members_footer_entries(
    state: &AppState,
    modal: &ChannelInfoModalState,
) -> &'static [(&'static str, &'static str)] {
    if modal.filter_focused {
        return &[
            ("↑/↓", "help.nav"),
            ("↵", "channel_info.footer_done"),
            ("Esc", "channel_info.footer_clear"),
        ];
    }
    let viewer_is_guest = state.me.as_ref().is_some_and(CurrentUser::is_guest);
    if can_manage_channel_members(state.channel_kind(modal.channel_id), viewer_is_guest) {
        &[
            ("Tab", "channel_info.footer_tab"),
            ("/", "channel_info.footer_filter"),
            ("a", "channel_info.footer_add"),
            ("r", "channel_info.footer_role"),
            ("d", "channel_info.footer_remove"),
            ("Esc", "help_modal.close"),
        ]
    } else {
        &[
            ("Tab", "channel_info.footer_tab"),
            ("/", "channel_info.footer_filter"),
            ("Esc", "help_modal.close"),
        ]
    }
}
