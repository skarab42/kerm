//! Author-grouped message stream with `tui-markdown`, emojis, and selection.

use kerm_chat_api::models::post::Post;
use kerm_chat_core::messages::{AuthorGroupKey, is_same_author_group};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use super::{
    message_item::PostRenderOptions,
    stream::{
        BuiltStream, StreamBuilder, StreamViewport, centered_divider, centered_divider_styled,
        render_cached_stream,
    },
};
use crate::{
    format::format_date,
    state::{AppState, FocusPane, LoadStatus, Overlay, PaginationState, PostMarkdownCache},
};

/// Renders the author-grouped message stream into `area`.
pub(crate) fn render_stream(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    if state.load_status == LoadStatus::LoadingMessages {
        render_loading_notice(frame, area, &t!("messages.loading"), state);
        return;
    }

    if state.active_channel_id.is_none() {
        render_notice(frame, area, &t!("messages.select_channel"), None, state);
        return;
    }

    if state.stream.buffer.posts.is_empty() {
        state.stream.last_max_scroll.set(0);
        let hint = t!("messages.empty_hint").into_owned();
        render_notice(frame, area, &t!("messages.empty"), Some(&hint), state);
        return;
    }

    let focused = state.focus == FocusPane::Messages && state.overlay == Overlay::None;
    let hyperlink_out = (state.osc8_hyperlinks && state.overlay == Overlay::None)
        .then_some(&state.hyperlink_regions);
    let top_line = render_cached_stream(
        frame,
        &state.stream,
        StreamViewport {
            area,
            focused,
            force_refresh: false,
            osc8_hyperlinks: state.osc8_hyperlinks,
            code_line_numbers: state.code_line_numbers,
            theme: state.theme,
            surface_bg: state.theme.surface_base,
        },
        hyperlink_out,
        |width, compact_viewport, post_cache| {
            build_stream_lines(state, width, compact_viewport, focused, post_cache)
        },
    );
    let mut regions = state.layout.get();
    regions.messages_stream = area;
    regions.stream_top_line = top_line;
    state.layout.set(regions);
}

fn render_loading_notice(frame: &mut Frame<'_>, area: Rect, message: &str, state: &AppState) {
    let spin = state.spinner_glyph();
    let lines = vec![
        Line::raw(""),
        Line::from(vec![
            Span::styled(
                format!("  {spin} "),
                Style::default().fg(state.theme.accent),
            ),
            Span::styled(
                message.to_owned(),
                Style::default().fg(state.theme.text_muted),
            ),
        ]),
    ];
    frame.render_widget(Paragraph::new(lines), area);
}

fn render_notice(
    frame: &mut Frame<'_>,
    area: Rect,
    message: &str,
    hint: Option<&str>,
    state: &AppState,
) {
    let mut lines = vec![
        Line::raw(""),
        Line::from(Span::styled(
            format!("  {message}"),
            Style::default().fg(state.theme.text_muted),
        )),
    ];
    if let Some(sub) = hint {
        lines.push(Line::from(Span::styled(
            format!("  {sub}"),
            Style::default()
                .fg(state.theme.text_muted)
                .add_modifier(Modifier::DIM),
        )));
    }
    frame.render_widget(Paragraph::new(lines), area);
}

fn build_stream_lines(
    state: &AppState,
    width: u16,
    compact_viewport: bool,
    show_selection: bool,
    post_cache: &mut PostMarkdownCache,
) -> BuiltStream {
    let mut builder = StreamBuilder::new(width, compact_viewport, post_cache);
    push_top_divider(&mut builder, state);

    let mut current_day = String::new();
    let mut last_author: Option<AuthorGroupKey> = None;
    let mut unread_divider_shown = false;

    for post in &state.stream.buffer.posts {
        let day = format_date(post.create_at);
        if day != current_day {
            push_divider_with_gap(
                &mut builder,
                centered_divider(&day, width, 18, &state.theme),
            );
            current_day = day;
            last_author = None;
        }
        if !unread_divider_shown
            && !post.is_ephemeral()
            && state
                .unread_divider_at
                .is_some_and(|ts| post.create_at > ts)
        {
            let style = Style::default()
                .fg(state.theme.badge_mention)
                .add_modifier(Modifier::BOLD);
            push_divider_with_gap(
                &mut builder,
                centered_divider_styled(&t!("messages.new_messages"), width, 18, style),
            );
            unread_divider_shown = true;
            last_author = None;
        }
        push_stream_post(&mut builder, post, &mut last_author, show_selection, state);
    }

    if state.newer_pagination == PaginationState::Loading {
        push_divider_with_gap(
            &mut builder,
            centered_divider(&t!("messages.loading_newer"), width, 18, &state.theme),
        );
    }
    builder.push(Line::raw(""));
    builder.finish()
}

fn push_divider_with_gap(builder: &mut StreamBuilder<'_>, divider: Line<'static>) {
    if !builder.lines.is_empty() {
        builder.push(Line::raw(""));
    }
    builder.push(divider);
}

fn push_stream_post(
    builder: &mut StreamBuilder<'_>,
    post: &Post,
    last_author: &mut Option<AuthorGroupKey>,
    show_selection: bool,
    state: &AppState,
) {
    let same_group =
        is_same_author_group(post, last_author.as_ref(), state.me.as_ref(), &state.users);
    if !same_group && !builder.lines.is_empty() {
        builder.push(Line::raw(""));
    }
    let selected = show_selection && state.stream.selected_post_id == Some(post.id);
    let opts = PostRenderOptions {
        grouped: same_group,
        selected,
        max_width: builder.width,
        compact_viewport: builder.compact_viewport,
        show_reply_badge: true,
        scroll_x: state.stream.post_scroll_x(post.id),
        transcript_expanded: state.stream.is_transcript_expanded(post.id),
    };
    builder.push_post(post, opts, state);
    *last_author = AuthorGroupKey::from_post(post, state.me.as_ref(), &state.users);
}

fn push_top_divider(builder: &mut StreamBuilder<'_>, state: &AppState) {
    if state.pagination == PaginationState::Loading {
        builder.push(centered_divider(
            &t!("messages.loading_older"),
            builder.width,
            18,
            &state.theme,
        ));
    } else if state.pagination == PaginationState::Exhausted && state.has_limitation {
        builder.push(centered_divider(
            &t!("messages.plan_limit"),
            builder.width,
            18,
            &state.theme,
        ));
    }
}
