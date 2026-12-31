//! Single-post block rendering (author header, `(edited)`, Markdown body, attachments, reactions).

mod header;
mod wrangler;

use kerm_chat_api::models::post::{Post, WranglerTranslation};
pub(super) use kerm_chat_core::messages::post_has_renderable_extras;
use kerm_tui::{format_inline_text, wrap_styled_spans};
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

pub(super) use self::header::{
    build_bot_badge, build_priority_badge, build_system_badge, resolve_author,
};
use self::{
    header::{AuthorHeader, build_author_header, info_card_badge_style, pinned_badge_style},
    wrangler::append_wrangler_system_post,
};
use super::{
    linked_markdown::{LinkedMarkdownOpts, RenderedLines, append_linked_markdown},
    mail_card::append_mail_card,
    message_attachments::{append_acknowledgements, append_attachments, append_reactions},
};
use crate::{format::format_hhmm, state::AppState};

/// Display width of the left gutter (`"  ▎ "`, `"  ┆ "`, or `"  ┃ "`).
const GUTTER_WIDTH: usize = 4;

/// Uniform right breathing margin mirroring the 2-column left gutter padding.
const RIGHT_MARGIN: usize = 2;

/// Width and horizontal-scroll context shared across a post body and its webhook attachments.
#[derive(Debug, Clone, Copy)]
pub(super) struct BodyLayout {
    pub(super) width: usize,
    pub(super) scroll_x: u16,
    pub(super) active_scrollbar: bool,
    pub(super) compact_viewport: bool,
}

impl BodyLayout {
    pub(super) fn sub_width(self, delta: usize) -> Self {
        Self {
            width: self.width.saturating_sub(delta).max(8),
            ..self
        }
    }
}

/// Rendering options for a single post block inside a channel or thread stream.
#[derive(Debug, Clone, Copy)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent per-post render flags passed from channel and thread stream builders"
)]
pub(super) struct PostRenderOptions {
    pub(super) grouped: bool,
    pub(super) selected: bool,
    pub(super) max_width: u16,
    pub(super) compact_viewport: bool,
    pub(super) show_reply_badge: bool,
    pub(super) scroll_x: u16,
    pub(super) transcript_expanded: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Gutter {
    pub(super) glyph: &'static str,
    pub(super) color: Color,
}

impl Gutter {
    const fn for_post(
        selected: bool,
        ephemeral: bool,
        nick_color: Color,
        theme: &kerm_tui::Theme,
    ) -> Self {
        let (glyph, color) = if selected {
            ("  ┃ ", theme.accent)
        } else if ephemeral {
            ("  ┆ ", theme.text_muted)
        } else {
            ("  ▎ ", nick_color)
        };
        Self { glyph, color }
    }
}

/// Appends the rendered lines for a single post (`post`) into `lines`.
pub(super) fn append_post_lines(
    lines: &mut RenderedLines,
    post: &Post,
    opts: PostRenderOptions,
    state: &AppState,
) {
    let time_str = format_hhmm(post.create_at);
    let body_width = usize::from(opts.max_width)
        .saturating_sub(GUTTER_WIDTH + RIGHT_MARGIN)
        .max(8);
    if post.is_system() {
        append_system_post(lines, post, &time_str, body_width, state);
        return;
    }

    let is_ephemeral = post.is_ephemeral();
    let author = resolve_author(post, state);
    let nick_color = state.theme.nick_color(&author.name);
    let gutter = Gutter::for_post(opts.selected, is_ephemeral, nick_color, &state.theme);
    let is_edited = post.edit_at.is_some_and(|ts| ts > 0);
    let has_info_card = post.info_card().is_some();
    if !opts.grouped {
        push_post_author_header(
            lines,
            post,
            (&author, &time_str, nick_color, gutter),
            (opts.selected, is_edited, has_info_card, is_ephemeral),
            state,
        );
    }

    let layout = BodyLayout {
        width: body_width,
        scroll_x: opts.scroll_x,
        active_scrollbar: opts.selected,
        compact_viewport: opts.compact_viewport,
    };
    if post.is_mail_attachment() {
        append_mail_card(lines, post, gutter, layout.width, state);
    }
    let body_tags = GroupedBodyTags {
        edited: opts.grouped && is_edited,
        pinned: opts.grouped && post.is_pinned,
        info_card: opts.grouped && has_info_card,
    };
    append_post_body(lines, post, gutter, (body_tags, layout), state);
    append_post_footer(
        lines,
        post,
        gutter,
        (opts.show_reply_badge, opts.transcript_expanded, layout),
        state,
    );
}

#[derive(Clone, Copy)]
struct GroupedBodyTags {
    edited: bool,
    pinned: bool,
    info_card: bool,
}

fn push_post_author_header(
    lines: &mut RenderedLines,
    post: &Post,
    (author, time_str, nick_color, gutter): (&header::ResolvedAuthor, &str, Color, Gutter),
    (selected, is_edited, has_info_card, is_ephemeral): (bool, bool, bool, bool),
    state: &AppState,
) {
    let author_style = if selected {
        state.theme.selection_style().add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(nick_color).add_modifier(Modifier::BOLD)
    };
    let header = AuthorHeader {
        author: &author.name,
        author_style,
        author_kind: author.kind,
        time_str,
        priority: post.priority_level(),
        is_edited,
        is_pinned: post.is_pinned,
        has_info_card,
        is_ephemeral,
        gutter,
    };
    lines.push(build_author_header(&header, state));
}

fn append_post_body(
    lines: &mut RenderedLines,
    post: &Post,
    gutter: Gutter,
    (body_tags, layout): (GroupedBodyTags, BodyLayout),
    state: &AppState,
) {
    let gutter_span = Span::styled(gutter.glyph, Style::default().fg(gutter.color));
    let mut tags = Vec::new();
    if body_tags.edited {
        tags.push(Span::styled(
            t!("messages.edited").into_owned(),
            Style::default().fg(state.theme.text_muted),
        ));
    }
    if body_tags.pinned {
        tags.push(Span::styled(
            t!("messages.pinned_badge").into_owned(),
            pinned_badge_style(&state.theme),
        ));
    }
    if body_tags.info_card {
        tags.push(Span::styled(
            t!("messages.info_card_badge").into_owned(),
            info_card_badge_style(&state.theme),
        ));
    }
    let suffix: Vec<Span<'static>> = tags
        .into_iter()
        .flat_map(|tag| [Span::raw("  "), tag])
        .collect();
    if post.message.trim().is_empty() && post_has_renderable_extras(post) {
        if !suffix.is_empty() {
            let mut spans = vec![gutter_span];
            spans.extend(suffix.into_iter().skip(1));
            lines.push(Line::from(spans));
        }
        return;
    }
    append_linked_markdown(
        lines,
        &[gutter_span],
        &post.message,
        LinkedMarkdownOpts {
            suffix: &suffix,
            max_width: layout.width,
            theme: &state.theme,
            osc8_hyperlinks: state.osc8_hyperlinks,
            code_line_numbers: state.code_line_numbers,
            scroll_x: layout.scroll_x,
            active_scrollbar: layout.active_scrollbar,
        },
    );
}

fn append_system_post(
    lines: &mut RenderedLines,
    post: &Post,
    time_str: &str,
    body_width: usize,
    state: &AppState,
) {
    if let Some(info) = post.wrangler_info()
        && info.translation != WranglerTranslation::Unknown
    {
        append_wrangler_system_post(lines, &info, time_str, body_width, state);
        return;
    }
    let body = format_inline_text(&post.message);
    append_plain_system_post(lines, &body, time_str, body_width, state);
}

fn append_plain_system_post(
    lines: &mut RenderedLines,
    body: &str,
    time_str: &str,
    body_width: usize,
    state: &AppState,
) {
    let muted = Style::default().fg(state.theme.text_muted);
    let text = Span::styled(format!("{body}  ({time_str})"), muted);
    for (idx, row) in wrap_styled_spans(vec![text], body_width)
        .into_iter()
        .enumerate()
    {
        let prefix = if idx == 0 { "  · " } else { "    " };
        let mut spans = vec![Span::styled(prefix, muted)];
        spans.extend(row);
        lines.push(Line::from(spans));
    }
}

fn append_post_footer(
    lines: &mut RenderedLines,
    post: &Post,
    gutter: Gutter,
    footer_opts: (bool, bool, BodyLayout),
    state: &AppState,
) {
    let (show_reply_badge, transcript_expanded, layout) = footer_opts;
    append_attachments(lines, post, gutter, (layout, transcript_expanded), state);
    append_acknowledgements(lines, post, gutter.glyph, gutter.color, state);
    append_reactions(lines, post, gutter.glyph, gutter.color, state);
    if show_reply_badge {
        append_reply_badge(lines, post, gutter.glyph, gutter.color, state);
    }
}

fn append_reply_badge(
    lines: &mut RenderedLines,
    post: &Post,
    bar_glyph: &'static str,
    bar_color: Color,
    state: &AppState,
) {
    if post.reply_count > 0 {
        let badge = t!("messages.replies_badge", count = post.reply_count).into_owned();
        lines.push(Line::from(vec![
            Span::styled(bar_glyph, Style::default().fg(bar_color)),
            Span::styled(
                format!("↳ {badge}"),
                Style::default().fg(state.theme.accent_secondary),
            ),
        ]));
    }
}

/// Renders Markdown text (`raw`) with shortcodes, sanitization, emoji padding, word wrapping,
/// and OSC 8 link tracking, prefixing every output line with `prefix`.
pub(super) fn append_prefixed_markdown(
    out: &mut RenderedLines,
    prefix: &[Span<'static>],
    raw: &str,
    layout: BodyLayout,
    state: &AppState,
) {
    append_linked_markdown(
        out,
        prefix,
        raw,
        LinkedMarkdownOpts {
            suffix: &[],
            max_width: layout.width,
            theme: &state.theme,
            osc8_hyperlinks: state.osc8_hyperlinks,
            code_line_numbers: state.code_line_numbers,
            scroll_x: layout.scroll_x,
            active_scrollbar: layout.active_scrollbar,
        },
    );
}
