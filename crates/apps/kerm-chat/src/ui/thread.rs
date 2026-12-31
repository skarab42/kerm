//! Thread panel (split pane on wide terminals, dedicated view on narrow).

use kerm_chat_core::messages::{AuthorGroupKey, is_same_author_group};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::{
    composer::{
        ComposerPreview, composer_divider_height, prepare_composer_preview,
        prune_occluded_hyperlinks, render_attachments_line, render_banner_if_present,
        render_composer_divider, render_editing_line, render_typing_line,
    },
    message_item::PostRenderOptions,
    stream::{BuiltStream, StreamBuilder, StreamViewport, centered_divider, render_cached_stream},
    thread_chrome::{format_replies_label, render_composer, render_header},
};
use crate::state::{
    AppState, CompletionVisibility, FocusPane, Overlay, PaginationState, PostMarkdownCache,
    ThreadState,
};

/// Link ID base for the thread stream so side-by-side split view never collides with channel IDs.
const THREAD_LINK_ID_BASE: u64 = 1 << 32;

/// Minimum terminal width for rendering the Thread panel side-by-side next to the chat column.
pub(crate) const THREAD_SPLIT_MIN_WIDTH: u16 = 110;

/// Renders the open Thread panel (header, root post + replies stream, and dedicated composer).
pub(crate) fn render(frame: &mut Frame<'_>, area: Rect, state: &AppState, is_narrow: bool) {
    let Some(thread) = state.thread.as_deref() else {
        return;
    };

    let previewing = state.is_thread_previewing();
    let header_h = kerm_tui::header_height(frame.area().height, &state.theme);
    let top_gap = u16::from(header_h >= 3);
    let preview = prepare_composer_preview(state, true, previewing, area);
    let preview_h = preview.as_ref().map_or(0, ComposerPreview::height);
    let div_h = composer_divider_height(state, true, previewing);
    let composer_height = if previewing {
        2
    } else {
        kerm_tui::composer_height(&thread.composer)
    };

    // Fixed 1-line transient slot mirrors the main chat column so both composer dividers stay
    // horizontally aligned across the split and entering edit mode never shifts the stream.
    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(header_h),        // aligned thread header
            Constraint::Length(top_gap),         // breathing room below 3-row header
            Constraint::Min(4),                  // root post + reply stream
            Constraint::Length(1), // fixed transient slot (editing / attachments / typing)
            Constraint::Length(preview_h), // docked live Markdown preview (0 when closed)
            Constraint::Length(div_h), // focus rule / length badge above thread composer
            Constraint::Length(composer_height), // dedicated thread reply composer or preview banner
        ])
        .split(area);

    record_thread_regions(state, area, sections[2], sections[6]);
    render_stream(frame, sections[2], state, thread, is_narrow);
    render_header(frame, sections[0], state, thread, is_narrow);
    let composer_focused = state.is_thread_composer_focused();
    let completions = thread_completions(state, thread, previewing, composer_focused);
    let overlay_bottom = render_thread_slot(frame, sections[3], state, thread, &completions);
    if is_narrow {
        render_banner_if_present(frame, sections[2], sections[3], overlay_bottom, state);
    }
    if let Some(preview) = preview {
        preview.render(frame, sections[4], state);
    }

    if previewing {
        kerm_tui::render_horizontal_divider(frame, sections[5], &state.theme, composer_focused);
        super::messages_header::render_preview_banner(frame, sections[6], state, composer_focused);
    } else {
        render_composer_divider(frame, sections[5], state, true, composer_focused);
        render_composer(frame, sections[6], state, thread, &completions);
    }
}

fn thread_completions(
    state: &AppState,
    thread: &ThreadState,
    previewing: bool,
    composer_focused: bool,
) -> Vec<crate::command::SlashCompletion> {
    if !previewing
        && composer_focused
        && thread.completion_visibility == CompletionVisibility::Visible
    {
        state.completions_for(true)
    } else {
        Vec::new()
    }
}

fn render_thread_slot(
    frame: &mut Frame<'_>,
    slot_area: Rect,
    state: &AppState,
    thread: &ThreadState,
    completions: &[crate::command::SlashCompletion],
) -> u16 {
    if state.editing_post.is_some_and(|e| e.in_thread) {
        render_editing_line(frame, slot_area, state);
    } else if let Some(entry) = state
        .editing_scheduled
        .as_ref()
        .filter(|e| e.root_id.is_some())
    {
        super::composer::render_editing_scheduled_line(
            frame,
            slot_area,
            state,
            entry.scheduled_at,
            kerm_chat_core::messages::ComposerPriority::default(),
        );
    } else if !thread.session.pending_attachments.is_empty() {
        render_attachments_line(
            frame,
            slot_area,
            state,
            &thread.session.pending_attachments,
            kerm_chat_core::messages::ComposerPriority::default(),
        );
    } else if state.is_thread_deactivated_dm() {
        super::composer::render_deactivated_dm_line(frame, slot_area, &state.theme);
    } else if let Some(activity) = thread_activity_label(state, thread) {
        render_typing_line(frame, slot_area, &activity, &state.theme);
    }
    let overlay_bottom = kerm_tui::render_completion_slot(
        frame,
        slot_area,
        &thread.composer,
        completions,
        &state.theme,
    );
    if overlay_bottom < slot_area.y {
        prune_occluded_hyperlinks(
            state,
            Rect::new(
                slot_area.x,
                overlay_bottom,
                slot_area.width,
                slot_area.y - overlay_bottom,
            ),
        );
    }
    overlay_bottom
}

fn thread_activity_label(state: &AppState, thread: &ThreadState) -> Option<String> {
    let ch = thread.session.channel_id;
    let root = thread.session.root_post_id;
    crate::i18n::format_activity_indicator(
        state.thread_recording_indicator(ch, root).as_ref(),
        state.thread_typing_indicator(ch, root).as_ref(),
    )
}

fn record_thread_regions(state: &AppState, area: Rect, stream: Rect, composer: Rect) {
    let mut regions = state.layout.get();
    regions.thread_area = area;
    regions.thread_stream = stream;
    regions.thread_composer = composer;
    state.layout.set(regions);
}

fn render_stream(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    thread: &ThreadState,
    is_narrow: bool,
) {
    let focused = state.focus == FocusPane::ThreadMessages && state.overlay == Overlay::None;
    let force_refresh = thread.session.loading && thread.reply_count() == 0;
    let hyperlink_out = (state.osc8_hyperlinks && state.overlay == Overlay::None)
        .then_some(&state.hyperlink_regions);
    let surface_bg = if !is_narrow
        && state.theme.has_panel_surface()
        && state.theme.surface_panel != state.theme.surface_base
    {
        state.theme.surface_panel
    } else {
        state.theme.surface_base
    };
    let top_line = render_cached_stream(
        frame,
        &thread.stream,
        StreamViewport {
            area,
            focused,
            force_refresh,
            osc8_hyperlinks: state.osc8_hyperlinks,
            code_line_numbers: state.code_line_numbers,
            theme: state.theme,
            surface_bg,
        },
        hyperlink_out,
        |width, compact_viewport, post_cache| {
            build_thread_lines(
                state,
                thread,
                (width, compact_viewport),
                focused,
                post_cache,
            )
        },
    );
    let mut regions = state.layout.get();
    regions.thread_stream_top_line = top_line;
    state.layout.set(regions);
}

fn build_thread_lines(
    state: &AppState,
    thread: &ThreadState,
    (width, compact_viewport): (u16, bool),
    show_selection: bool,
    post_cache: &mut PostMarkdownCache,
) -> BuiltStream {
    let mut builder =
        StreamBuilder::with_link_id_base(width, compact_viewport, THREAD_LINK_ID_BASE, post_cache);

    if let Some(root) = thread.root_post() {
        let selected = show_selection && thread.stream.selected_post_id == Some(root.id);
        let opts = PostRenderOptions {
            grouped: false,
            selected,
            max_width: builder.width,
            compact_viewport: builder.compact_viewport,
            show_reply_badge: false,
            scroll_x: thread.stream.post_scroll_x(root.id),
            transcript_expanded: thread.stream.is_transcript_expanded(root.id),
        };
        builder.push_post(root, opts, state);
    }

    builder.push(Line::raw(""));
    push_thread_replies(&mut builder, state, thread, show_selection);
    builder.push(Line::raw(""));
    builder.finish()
}

fn push_thread_replies(
    builder: &mut StreamBuilder<'_>,
    state: &AppState,
    thread: &ThreadState,
    show_selection: bool,
) {
    let replies: Vec<_> = thread
        .stream
        .buffer
        .posts
        .iter()
        .filter(|post| post.id != thread.session.root_post_id)
        .collect();

    if thread.session.loading && replies.is_empty() {
        push_thread_notice(builder, true, state);
        return;
    }
    if replies.is_empty() {
        push_thread_notice(builder, false, state);
        return;
    }

    let reply_count = thread.reply_count();
    if reply_count > 0 {
        let label = format_replies_label(reply_count);
        builder.push(centered_divider(&label, builder.width, 14, &state.theme));
    }
    if thread.session.pagination == PaginationState::Loading {
        builder.push(centered_divider(
            &t!("messages.loading_older"),
            builder.width,
            14,
            &state.theme,
        ));
    }
    let mut last_author: Option<AuthorGroupKey> = None;
    for reply in replies {
        let same_group =
            is_same_author_group(reply, last_author.as_ref(), state.me.as_ref(), &state.users);
        if !same_group {
            builder.push(Line::raw(""));
        }
        let selected = show_selection && thread.stream.selected_post_id == Some(reply.id);
        let opts = PostRenderOptions {
            grouped: same_group,
            selected,
            max_width: builder.width,
            compact_viewport: builder.compact_viewport,
            show_reply_badge: false,
            scroll_x: thread.stream.post_scroll_x(reply.id),
            transcript_expanded: thread.stream.is_transcript_expanded(reply.id),
        };
        builder.push_post(reply, opts, state);
        last_author = AuthorGroupKey::from_post(reply, state.me.as_ref(), &state.users);
    }
}

fn push_thread_notice(builder: &mut StreamBuilder<'_>, loading: bool, state: &AppState) {
    let line = if loading {
        let spin = state.spinner_glyph();
        Line::from(vec![
            Span::styled(
                format!("  {spin} "),
                Style::default().fg(state.theme.accent),
            ),
            Span::styled(
                t!("thread.loading").into_owned(),
                Style::default().fg(state.theme.text_muted),
            ),
        ])
    } else {
        Line::from(Span::styled(
            format!("  {}", t!("thread.empty")),
            Style::default()
                .fg(state.theme.text_muted)
                .add_modifier(Modifier::DIM),
        ))
    };
    builder.push(line);
}
