//! Live-room layout built on `kerm-tui`'s shared shell, composer, completion, and toast widgets.

use kerm_tui::{
    CommonGlobalAction, CompletionVisibility, SlashCompletion, composer_height, header_height,
    render_app_shell, render_banner_toast, render_completion_slot, render_composer_rule,
    render_ghost_text, render_horizontal_divider, render_open_composer,
};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use super::room_header::render_room_header;
use crate::state::{AppState, Overlay, TranscriptViewRequest};

/// Renders the room view into `area` using the shared `kerm-tui` shell.
pub(super) fn render(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let shell = render_app_shell(frame, area, &state.theme);
    let mut regions = state.layout.get();
    regions.sidebar = shell.sidebar;
    state.layout.set(regions);

    super::room_sidebar::render(frame, shell.sidebar, state);
    render_workspace(frame, shell.main, state);
    super::room_footer::render_status_strip(frame, shell.status_strip, state);
    super::room_footer::render_help_bar(frame, shell.help_bar, state);
}

struct WorkspaceAreas {
    header: Rect,
    video: Option<(Rect, Rect)>,
    chat: Rect,
    slot: Rect,
    comp_div: Rect,
    composer: Rect,
}

fn render_workspace(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let composer_height = composer_height(&state.composer);
    let active_video = state.active_video_source();

    let header_h = header_height(frame.area().height, &state.theme);
    let comp_div_h = u16::from(!state.theme.has_input_surface());
    let areas = split_workspace(
        area,
        header_h,
        comp_div_h,
        composer_height,
        active_video.is_some(),
    );

    let mut regions = state.layout.get();
    regions.chat_area = areas.chat;
    regions.composer = areas.composer;
    state.layout.set(regions);

    if let (Some(source), Some((stage_area, div_area))) = (active_video.as_ref(), areas.video) {
        super::room_video::render(frame, stage_area, state, source);
        render_horizontal_divider(frame, div_area, &state.theme, false);
    }
    let effective_scroll = render_chat_stream(frame, areas.chat, state);
    render_room_header(frame, areas.header, state, effective_scroll);
    render_transient_overlays(frame, areas.chat, areas.slot, state);
    render_composer_rule(
        frame,
        areas.comp_div,
        &state.theme,
        state.is_composer_focused(),
        None,
    );
    render_composer(frame, areas.composer, state);
}

fn split_workspace(
    area: Rect,
    header_h: u16,
    comp_div_h: u16,
    composer_height: u16,
    has_video: bool,
) -> WorkspaceAreas {
    let top_gap = u16::from(header_h >= 3);
    let avail_video = area
        .height
        .saturating_sub(header_h + top_gap + comp_div_h + composer_height + 6);
    if has_video && avail_video >= 5 {
        let s = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(header_h),
                Constraint::Length(top_gap),
                Constraint::Length(avail_video.min(18)),
                Constraint::Length(1),
                Constraint::Min(4),
                Constraint::Length(1),
                Constraint::Length(comp_div_h),
                Constraint::Length(composer_height),
            ])
            .split(area);
        return WorkspaceAreas {
            header: s[0],
            video: Some((s[2], s[3])),
            chat: s[4],
            slot: s[5],
            comp_div: s[6],
            composer: s[7],
        };
    }
    let s = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(header_h),
            Constraint::Length(top_gap),
            Constraint::Min(6),
            Constraint::Length(1),
            Constraint::Length(comp_div_h),
            Constraint::Length(composer_height),
        ])
        .split(area);
    WorkspaceAreas {
        header: s[0],
        video: None,
        chat: s[2],
        slot: s[3],
        comp_div: s[4],
        composer: s[5],
    }
}

fn render_chat_stream(frame: &mut Frame<'_>, area: Rect, state: &AppState) -> u16 {
    if state.messages.is_empty() {
        state.transcript_cache.borrow_mut().clear_anchor();
        let mut regions = state.layout.get();
        regions.chat_max_scroll = 0;
        state.layout.set(regions);

        let empty_msg = state
            .keymap
            .common
            .global
            .primary_key(CommonGlobalAction::FocusNext)
            .map_or_else(
                || t!("room.chat_empty_no_key").into_owned(),
                |key| t!("room.chat_empty", key = key.as_str()).into_owned(),
            );
        let notice = Line::from(Span::styled(
            format!("  {empty_msg}"),
            Style::default().fg(state.theme.text_muted),
        ));
        let lines = if header_height(frame.area().height, &state.theme) >= 3 {
            vec![notice]
        } else {
            vec![Line::raw(""), notice]
        };
        frame.render_widget(Paragraph::new(lines), area);
        return 0;
    }

    let mut cache = state.transcript_cache.borrow_mut();
    let viewport = cache.prepare_viewport(TranscriptViewRequest {
        messages: &state.messages,
        messages_revision: state.messages_revision,
        first_message_seq: state.first_message_seq,
        theme: &state.theme,
        width: area.width,
        height: area.height,
        scroll_offset: state.chat_scroll_offset,
    });

    let mut regions = state.layout.get();
    regions.chat_max_scroll = viewport.max_scroll;
    state.layout.set(regions);

    let visible = cache.visible_lines(viewport.scroll_y, usize::from(area.height));
    frame.render_widget(Paragraph::new(visible), area);
    viewport.effective_scroll
}

fn render_transient_overlays(
    frame: &mut Frame<'_>,
    stream_area: Rect,
    slot_area: Rect,
    state: &AppState,
) {
    let completions = active_completions(state);
    let overlay_bottom = render_completion_slot(
        frame,
        slot_area,
        &state.composer,
        &completions,
        &state.theme,
    );

    if let Some(banner) = &state.banner
        && state.overlay == Overlay::None
    {
        let dismiss = state
            .keymap
            .common
            .global
            .primary_key(CommonGlobalAction::Dismiss)
            .unwrap_or_default();
        render_banner_toast(
            frame,
            (stream_area, slot_area, overlay_bottom),
            state.banner_kind,
            (banner, dismiss.as_str()),
            &state.theme,
        );
    }
}

fn active_completions(state: &AppState) -> Vec<SlashCompletion> {
    if state.is_composer_focused() && state.completion_visibility == CompletionVisibility::Visible {
        state.slash_completions()
    } else {
        Vec::new()
    }
}

fn render_composer(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let textarea_area = render_open_composer(
        frame,
        area,
        state.is_composer_focused(),
        &state.composer,
        &state.theme,
    );
    let completions = active_completions(state);
    render_ghost_text(
        frame,
        textarea_area,
        &state.composer,
        &completions,
        &state.theme,
    );
}
