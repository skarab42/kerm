//! Single-post block rendering (author header, `(edited)`, Markdown body, attachments, reactions).

use kerm_chat_api::models::post::Post;
use kerm_chat_core::attachments::parse_embed;
use kerm_tui::{format_inline_text, wrap_styled_spans};
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::message_attachments::{append_attachments, append_reactions};
use crate::{
    format::{format_hhmm, prepare_chat_markdown, sanitize_terminal_text},
    state::AppState,
};

/// Display width of the left gutter (`"  ▎ "` or `"  ┃ "`).
const GUTTER_WIDTH: usize = 4;

/// Rendering options for a single post block inside a channel or thread stream.
#[derive(Debug, Clone, Copy)]
pub(super) struct PostRenderOptions {
    pub(super) grouped: bool,
    pub(super) selected: bool,
    pub(super) max_width: u16,
    pub(super) show_reply_badge: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Gutter {
    pub(super) glyph: &'static str,
    pub(super) color: Color,
}

impl Gutter {
    const fn for_post(selected: bool, nick_color: Color, accent: Color) -> Self {
        if selected {
            Self {
                glyph: "  ┃ ",
                color: accent,
            }
        } else {
            Self {
                glyph: "  ▎ ",
                color: nick_color,
            }
        }
    }
}

/// Appends the rendered lines for a single post (`post`) into `lines`.
pub(super) fn append_post_lines(
    lines: &mut Vec<Line<'static>>,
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

    let author = resolve_author(post, state);
    let nick_color = state.theme.nick_color(&author.name);
    let gutter = Gutter::for_post(opts.selected, nick_color, state.theme.accent);
    let is_edited = post.edit_at.is_some_and(|ts| ts > 0);
    if !opts.grouped {
        lines.push(build_author_header(
            &AuthorHeader {
                author: &author.name,
                is_bot: author.is_bot,
                time_str: &time_str,
                is_edited,
                gutter,
                nick_color,
                selected: opts.selected,
            },
            state,
        ));
    }

    append_post_body(
        lines,
        post,
        gutter,
        (opts.grouped && is_edited, body_width),
        state,
    );
    append_post_footer(
        lines,
        post,
        gutter,
        (opts.show_reply_badge, body_width),
        state,
    );
}

fn append_post_body(
    lines: &mut Vec<Line<'static>>,
    post: &Post,
    gutter: Gutter,
    body_opts: (bool, usize),
    state: &AppState,
) {
    let (show_grouped_edited, body_width) = body_opts;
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
    append_markdown_with_suffix(
        lines,
        &[gutter_span],
        &post.message,
        MarkdownSuffixOpts {
            suffix: suffix.as_ref(),
            max_width: body_width,
            theme: &state.theme,
        },
    );
}

pub(super) fn post_has_renderable_extras(post: &Post) -> bool {
    post.message_attachments()
        .iter()
        .any(super::webhook_attachments::attachment_is_renderable)
        || !post.permalink_embeds().is_empty()
        || post.metadata.as_ref().is_some_and(|meta| {
            !meta.files.is_empty()
                || meta
                    .embeds
                    .iter()
                    .any(|embed| embed.kind != "permalink" && parse_embed(embed).title.is_some())
        })
}

fn append_system_post(
    lines: &mut Vec<Line<'static>>,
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
    lines: &mut Vec<Line<'static>>,
    post: &Post,
    gutter: Gutter,
    footer_opts: (bool, usize),
    state: &AppState,
) {
    let (show_reply_badge, body_width) = footer_opts;
    append_attachments(lines, post, gutter, body_width, state);
    append_reactions(lines, post, gutter.glyph, gutter.color, state);
    if show_reply_badge {
        append_reply_badge(lines, post, gutter.glyph, gutter.color, state);
    }
}

struct AuthorHeader<'a> {
    author: &'a str,
    is_bot: bool,
    time_str: &'a str,
    is_edited: bool,
    gutter: Gutter,
    nick_color: Color,
    selected: bool,
}

fn build_author_header(info: &AuthorHeader<'_>, state: &AppState) -> Line<'static> {
    let header_style = if info.selected {
        state.theme.selection_style().add_modifier(Modifier::BOLD)
    } else {
        Style::default()
            .fg(info.nick_color)
            .add_modifier(Modifier::BOLD)
    };
    let mut header = vec![
        Span::styled(info.gutter.glyph, Style::default().fg(info.gutter.color)),
        Span::styled(info.author.to_owned(), header_style),
    ];
    if info.is_bot {
        header.push(Span::raw(" "));
        header.push(build_bot_badge(&state.theme));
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
    Line::from(header)
}

pub(super) fn build_bot_badge(theme: &kerm_tui::Theme) -> Span<'static> {
    Span::styled(
        format!(" {} ", t!("messages.bot_badge")),
        theme.badge_style(theme.accent_secondary),
    )
}

fn append_reply_badge(
    lines: &mut Vec<Line<'static>>,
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

#[derive(Clone, Copy)]
struct MarkdownSuffixOpts<'a> {
    suffix: Option<&'a Span<'static>>,
    max_width: usize,
    theme: &'a kerm_tui::Theme,
}

/// Renders Markdown text (`raw`) with shortcodes, sanitization, emoji padding, and word wrapping,
/// prefixing every output line with `prefix`.
pub(super) fn append_prefixed_markdown(
    out: &mut Vec<Line<'static>>,
    prefix: &[Span<'static>],
    raw: &str,
    max_width: usize,
    theme: &kerm_tui::Theme,
) {
    append_markdown_with_suffix(
        out,
        prefix,
        raw,
        MarkdownSuffixOpts {
            suffix: None,
            max_width,
            theme,
        },
    );
}

fn append_markdown_with_suffix(
    out: &mut Vec<Line<'static>>,
    prefix: &[Span<'static>],
    raw: &str,
    opts: MarkdownSuffixOpts<'_>,
) {
    let body = prepare_chat_markdown(raw);
    let rendered = super::markdown::render_markdown(&body, opts.theme);
    let last_idx = rendered.lines.len().saturating_sub(1);
    for (idx, line) in rendered.lines.into_iter().enumerate() {
        let mut raw_spans: Vec<Span<'static>> = line
            .spans
            .into_iter()
            .map(|span| Span::styled(span.content.into_owned(), span.style))
            .collect();
        if idx == last_idx
            && let Some(tag) = opts.suffix
        {
            raw_spans.push(tag.clone());
        }
        for wrapped in wrap_styled_spans(raw_spans, opts.max_width) {
            let mut spans = prefix.to_vec();
            spans.extend(wrapped);
            out.push(Line::from(spans));
        }
    }
}

pub(super) struct ResolvedAuthor {
    pub(super) name: String,
    pub(super) is_bot: bool,
}

/// Returns `true` if `post` originates from a webhook, bot integration, or bot user account.
pub(super) fn post_is_bot(post: &Post, state: &AppState) -> bool {
    if post.is_from_integration() {
        return true;
    }
    if let Some(me) = &state.me
        && me.id == post.user_id
    {
        return me.is_bot;
    }
    state.users.get(&post.user_id).is_some_and(|u| u.is_bot)
}

pub(super) fn resolve_author(post: &Post, state: &AppState) -> ResolvedAuthor {
    let user_label = if let Some(me) = &state.me
        && me.id == post.user_id
    {
        Some(me.display_label())
    } else {
        state
            .users
            .get(&post.user_id)
            .map(kerm_chat_api::models::user::User::display_label)
    };
    let is_bot = post_is_bot(post, state);
    let raw_name = is_bot
        .then(|| post.author_override())
        .flatten()
        .or(user_label)
        .map_or_else(|| t!("messages.unknown_author").into_owned(), str::to_owned);
    ResolvedAuthor {
        name: sanitize_terminal_text(&raw_name),
        is_bot,
    }
}
