//! Single-post block rendering (author header, `(edited)`, Markdown body, attachments, reactions).

use kerm_chat_api::models::post::Post;
pub(super) use kerm_chat_core::messages::post_has_renderable_extras;
use kerm_chat_core::messages::{AuthorKind, resolve_author as core_resolve_author};
use kerm_tui::{format_inline_text, wrap_styled_spans};
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::{
    linked_markdown::{LinkedMarkdownOpts, RenderedLines, append_linked_markdown},
    message_attachments::{append_attachments, append_reactions},
};
use crate::{
    format::{format_hhmm, sanitize_terminal_text},
    state::AppState,
};

/// Display width of the left gutter (`"  ▎ "`, `"  ┆ "`, or `"  ┃ "`).
const GUTTER_WIDTH: usize = 4;

/// Width and horizontal-scroll context shared across a post body and its webhook attachments.
#[derive(Debug, Clone, Copy)]
pub(super) struct BodyLayout {
    pub(super) width: usize,
    pub(super) scroll_x: u16,
    pub(super) active_scrollbar: bool,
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
pub(super) struct PostRenderOptions {
    pub(super) grouped: bool,
    pub(super) selected: bool,
    pub(super) max_width: u16,
    pub(super) show_reply_badge: bool,
    pub(super) scroll_x: u16,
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
        .saturating_sub(GUTTER_WIDTH)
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
    if !opts.grouped {
        let author_style = if opts.selected {
            state.theme.selection_style().add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(nick_color).add_modifier(Modifier::BOLD)
        };
        let header = AuthorHeader {
            author: &author.name,
            author_style,
            author_kind: author.kind,
            time_str: &time_str,
            is_edited,
            is_ephemeral,
            gutter,
        };
        lines.push(build_author_header(&header, state));
    }

    let layout = BodyLayout {
        width: body_width,
        scroll_x: opts.scroll_x,
        active_scrollbar: opts.selected,
    };
    append_post_body(
        lines,
        post,
        gutter,
        (opts.grouped && is_edited, layout),
        state,
    );
    append_post_footer(lines, post, gutter, (opts.show_reply_badge, layout), state);
}

fn append_post_body(
    lines: &mut RenderedLines,
    post: &Post,
    gutter: Gutter,
    body_opts: (bool, BodyLayout),
    state: &AppState,
) {
    let (show_grouped_edited, layout) = body_opts;
    let gutter_span = Span::styled(gutter.glyph, Style::default().fg(gutter.color));
    let edited_tag = show_grouped_edited.then(|| t!("messages.edited").into_owned());
    if post.message.trim().is_empty() && post_has_renderable_extras(post) {
        if let Some(tag) = edited_tag {
            lines.push(Line::from(vec![
                gutter_span,
                Span::styled(tag, Style::default().fg(state.theme.text_muted)),
            ]));
        }
        return;
    }
    let suffix = edited_tag.map(|tag| {
        Span::styled(
            format!("  {tag}"),
            Style::default().fg(state.theme.text_muted),
        )
    });
    append_linked_markdown(
        lines,
        &[gutter_span],
        &post.message,
        LinkedMarkdownOpts {
            suffix: suffix.as_ref(),
            max_width: layout.width,
            theme: &state.theme,
            osc8_hyperlinks: state.osc8_hyperlinks,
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
    let body = format_inline_text(&post.message);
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
    footer_opts: (bool, BodyLayout),
    state: &AppState,
) {
    let (show_reply_badge, layout) = footer_opts;
    append_attachments(lines, post, gutter, layout, state);
    append_reactions(lines, post, gutter.glyph, gutter.color, state);
    if show_reply_badge {
        append_reply_badge(lines, post, gutter.glyph, gutter.color, state);
    }
}

struct AuthorHeader<'a> {
    author: &'a str,
    author_style: Style,
    author_kind: AuthorKind,
    time_str: &'a str,
    is_edited: bool,
    is_ephemeral: bool,
    gutter: Gutter,
}

fn build_author_header(info: &AuthorHeader<'_>, state: &AppState) -> Line<'static> {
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
    if info.is_edited {
        header.push(Span::styled(
            format!("  {}", t!("messages.edited")),
            Style::default().fg(state.theme.text_muted),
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

fn build_pill_badge(label: &str, color: Color, theme: &kerm_tui::Theme) -> Span<'static> {
    Span::styled(format!(" {label} "), theme.badge_style(color))
}

pub(super) fn build_bot_badge(theme: &kerm_tui::Theme) -> Span<'static> {
    build_pill_badge(&t!("messages.bot_badge"), theme.accent_secondary, theme)
}

pub(super) fn build_system_badge(theme: &kerm_tui::Theme) -> Span<'static> {
    build_pill_badge(&t!("messages.system_badge"), theme.text_muted, theme)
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
            suffix: None,
            max_width: layout.width,
            theme: &state.theme,
            osc8_hyperlinks: state.osc8_hyperlinks,
            scroll_x: layout.scroll_x,
            active_scrollbar: layout.active_scrollbar,
        },
    );
}

pub(super) struct ResolvedAuthor {
    pub(super) name: String,
    pub(super) kind: AuthorKind,
}

pub(super) fn resolve_author(post: &Post, state: &AppState) -> ResolvedAuthor {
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
