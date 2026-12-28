//! Localized rendering and OSC 8 permalink support for `system_wrangler` move-thread posts.

use kerm_chat_api::models::post::{WranglerPostInfo, WranglerTranslation};
use kerm_tui::{LinkedSpan, wrap_linked_spans_detailed};
use ratatui::{
    style::{Color, Modifier, Style},
    text::Span,
};
use rust_i18n::t;

use super::{GUTTER_WIDTH, append_plain_system_post};
use crate::{
    format::sanitize_terminal_text,
    state::AppState,
    ui::linked_markdown::{RenderedLines, push_wrapped_row_spans},
};

pub(super) fn append_wrangler_system_post(
    lines: &mut RenderedLines,
    info: &WranglerPostInfo,
    time_str: &str,
    body_width: usize,
    state: &AppState,
) {
    let Some((body, link_url)) = resolve_wrangler_copy(info) else {
        return;
    };
    let Some(url) = link_url else {
        append_plain_system_post(lines, &body, time_str, body_width, state);
        return;
    };
    append_linked_wrangler_post(lines, (body, url), (time_str, body_width), state);
}

fn resolve_wrangler_copy(info: &WranglerPostInfo) -> Option<(String, Option<String>)> {
    let permalink = info
        .moved_thread_permalink
        .as_deref()
        .map(sanitize_terminal_text)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let count = info.num_messages.unwrap_or(0);
    let pair = match info.translation {
        WranglerTranslation::ChannelMultipleMessages => {
            let key = if permalink.is_some() {
                "wrangler.channel_multiple_with_link"
            } else {
                "wrangler.channel_multiple"
            };
            (t!(key, count = count).into_owned(), permalink)
        }
        WranglerTranslation::ChannelOneMessage => {
            let key = if permalink.is_some() {
                "wrangler.channel_one_with_link"
            } else {
                "wrangler.channel_one"
            };
            (t!(key).into_owned(), permalink)
        }
        WranglerTranslation::DirectOrGroupMultipleMessages => (
            t!("wrangler.dm_gm_multiple", count = count).into_owned(),
            None,
        ),
        WranglerTranslation::DirectOrGroupOneMessage => {
            (t!("wrangler.dm_gm_one").into_owned(), None)
        }
        WranglerTranslation::FromAnotherChannel => {
            (t!("wrangler.from_another_channel").into_owned(), None)
        }
        WranglerTranslation::Unknown => return None,
    };
    Some(pair)
}

fn append_linked_wrangler_post(
    lines: &mut RenderedLines,
    (body, url): (String, String),
    (time_str, body_width): (&str, usize),
    state: &AppState,
) {
    let muted = Style::default().fg(state.theme.text_muted);
    let link_fg = if state.theme.monochrome {
        Color::Reset
    } else {
        state.theme.accent_secondary
    };
    let link_style = Style::default()
        .fg(link_fg)
        .add_modifier(Modifier::UNDERLINED);
    let osc8_url = (url.starts_with("https://") || url.starts_with("http://")).then(|| url.clone());
    let linked_spans = vec![
        LinkedSpan {
            span: Span::styled(body, muted),
            link_url: None,
        },
        LinkedSpan {
            span: Span::styled(url, link_style),
            link_url: osc8_url,
        },
        LinkedSpan {
            span: Span::styled(format!("  ({time_str})"), muted),
            link_url: None,
        },
    ];
    let first_prefix = [Span::styled("  · ", muted)];
    let cont_prefix = [Span::styled("    ", muted)];
    let mut active_link = None;
    for (idx, row) in wrap_linked_spans_detailed(linked_spans, body_width)
        .into_iter()
        .enumerate()
    {
        let prefix = if idx == 0 {
            &first_prefix[..]
        } else {
            &cont_prefix[..]
        };
        push_wrapped_row_spans(
            lines,
            (&row.spans, false),
            (prefix, "    ", GUTTER_WIDTH),
            state.osc8_hyperlinks,
            &mut active_link,
        );
    }
}
