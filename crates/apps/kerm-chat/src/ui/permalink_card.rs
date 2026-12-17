//! Compact quote-card rendering for internal kChat permalink embeds (`type == "permalink"`).

use kerm_chat_api::models::post::{PermalinkEmbed, Post};
use kerm_tui::{WrappedRow, render_markdown, truncate_to_width, wrap_styled_spans_detailed};
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::message_item::{Gutter, build_bot_badge, resolve_author};
use crate::{
    format::{format_date, format_hhmm, prepare_chat_markdown, sanitize_terminal_text},
    state::AppState,
};

/// Maximum number of wrapped body lines rendered inside a quoted permalink card.
const MAX_BODY_LINES: usize = 3;

/// Appends compact 1-level-deep quote cards for each [`PermalinkEmbed`] into `lines`.
pub(super) fn append_permalink_embeds(
    lines: &mut Vec<Line<'static>>,
    embeds: &[PermalinkEmbed],
    gutter: Gutter,
    body_width: usize,
    state: &AppState,
) {
    let gutter_span = Span::styled(gutter.glyph, Style::default().fg(gutter.color));
    let bar_color = if state.theme.monochrome {
        Color::Reset
    } else {
        state.theme.accent_secondary
    };
    let card_prefix = [
        gutter_span,
        Span::styled("┃ ", Style::default().fg(bar_color)),
    ];
    let card_width = body_width.saturating_sub(2).max(8);

    for embed in embeds {
        append_single_permalink(lines, embed, &card_prefix, card_width, state);
    }
}

fn append_single_permalink(
    lines: &mut Vec<Line<'static>>,
    embed: &PermalinkEmbed,
    prefix: &[Span<'static>],
    card_width: usize,
    state: &AppState,
) {
    lines.push(build_permalink_header(
        &embed.post,
        prefix,
        card_width,
        state,
    ));
    append_permalink_body(lines, &embed.post, prefix, card_width, state);
    lines.push(build_permalink_footer(embed, prefix, card_width, state));
}

fn build_permalink_header(
    post: &Post,
    prefix: &[Span<'static>],
    card_width: usize,
    state: &AppState,
) -> Line<'static> {
    let author = resolve_author(post, state);
    let badge = author.is_bot.then(|| build_bot_badge(&state.theme));
    let badge_w = badge.as_ref().map_or(0, |span| span.width() + 1);
    let name_max = card_width.saturating_sub(badge_w).max(1);
    let display_name = truncate_to_width(&author.name, name_max);
    let nick_style = Style::default()
        .fg(state.theme.nick_color(&author.name))
        .add_modifier(Modifier::BOLD);

    let mut spans = prefix.to_vec();
    spans.push(Span::styled(display_name, nick_style));
    if let Some(badge_span) = badge {
        spans.push(Span::raw(" "));
        spans.push(badge_span);
    }
    Line::from(spans)
}

fn append_permalink_body(
    lines: &mut Vec<Line<'static>>,
    post: &Post,
    prefix: &[Span<'static>],
    card_width: usize,
    state: &AppState,
) {
    if post.delete_at.is_some_and(|ts| ts > 0) {
        let notice = t!("messages.permalink_deleted").into_owned();
        let style = Style::default()
            .fg(state.theme.text_muted)
            .add_modifier(Modifier::ITALIC);
        append_muted_notice(lines, prefix, &notice, style, card_width);
        return;
    }

    if !post.message.trim().is_empty() {
        append_capped_markdown(lines, prefix, &post.message, card_width, &state.theme);
        return;
    }

    if let Some(summary) = post.attachment_summary() {
        append_capped_markdown(lines, prefix, &summary, card_width, &state.theme);
        return;
    }

    let file_count = post.metadata.as_ref().map_or(0, |meta| meta.files.len());
    if file_count > 0 {
        let label = if file_count == 1 {
            t!("messages.permalink_file_one").into_owned()
        } else {
            t!("messages.permalink_files_many", count = file_count).into_owned()
        };
        let style = Style::default().fg(state.theme.text_muted);
        append_muted_notice(lines, prefix, &label, style, card_width);
    }
}

fn append_muted_notice(
    lines: &mut Vec<Line<'static>>,
    prefix: &[Span<'static>],
    text: &str,
    style: Style,
    card_width: usize,
) {
    let mut spans = prefix.to_vec();
    spans.push(Span::styled(truncate_to_width(text, card_width), style));
    lines.push(Line::from(spans));
}

fn append_capped_markdown(
    out: &mut Vec<Line<'static>>,
    prefix: &[Span<'static>],
    raw: &str,
    card_width: usize,
    theme: &kerm_tui::Theme,
) {
    let body = prepare_chat_markdown(raw);
    let rendered = render_markdown(&body, theme);
    let mut wrapped_rows: Vec<WrappedRow> = Vec::new();
    let mut truncated = false;

    for line in rendered.lines {
        for row in wrap_styled_spans_detailed(line.spans, card_width) {
            if wrapped_rows.len() == MAX_BODY_LINES {
                truncated = true;
                break;
            }
            wrapped_rows.push(row);
        }
        if truncated {
            break;
        }
    }

    if truncated && let Some(last_row) = wrapped_rows.last_mut() {
        last_row.spans =
            append_ellipsis_within_width(std::mem::take(&mut last_row.spans), card_width);
    }

    let continuation_indent = " ".repeat(prefix.iter().map(Span::width).sum());
    for row in wrapped_rows {
        out.push(row.into_prefixed_line(prefix, &continuation_indent));
    }
}

fn append_ellipsis_within_width(spans: Vec<Span<'static>>, max_width: usize) -> Vec<Span<'static>> {
    if max_width == 0 {
        return Vec::new();
    }
    let budget = max_width.saturating_sub(1);
    let mut out = Vec::with_capacity(spans.len() + 1);
    let mut used = 0_usize;
    let mut last_style = Style::default();

    for span in spans {
        last_style = span.style;
        let width = span.width();
        if used + width <= budget {
            out.push(span);
            used += width;
            continue;
        }
        let remaining = budget.saturating_sub(used);
        if remaining > 0 {
            let clipped = truncate_to_width(&format!("{} ", span.content), remaining + 1);
            out.push(Span::styled(clipped, span.style));
        } else {
            out.push(Span::styled("…", span.style));
        }
        return out;
    }

    out.push(Span::styled("…", last_style));
    out
}

fn build_permalink_footer(
    embed: &PermalinkEmbed,
    prefix: &[Span<'static>],
    card_width: usize,
    state: &AppState,
) -> Line<'static> {
    let timestamp = format!(
        "{} {}",
        format_date(embed.post.create_at),
        format_hhmm(embed.post.create_at)
    );
    let footer = format_footer_text(
        format_channel_label(
            embed.channel_display_name.as_deref(),
            embed.channel_type.as_deref(),
        ),
        &timestamp,
        card_width,
    );
    let mut spans = prefix.to_vec();
    spans.push(Span::styled(
        footer,
        Style::default().fg(state.theme.text_muted),
    ));
    Line::from(spans)
}

fn format_footer_text(channel: Option<String>, timestamp: &str, card_width: usize) -> String {
    let suffix = format!(" · {timestamp}");
    let suffix_w = Span::raw(&suffix).width();
    if let Some(channel_label) = channel
        && card_width > suffix_w + 2
    {
        let channel_budget = card_width - suffix_w;
        return format!(
            "{}{suffix}",
            truncate_to_width(&channel_label, channel_budget)
        );
    }
    truncate_to_width(timestamp, card_width)
}

pub(super) fn format_channel_label(
    channel_display_name: Option<&str>,
    channel_type: Option<&str>,
) -> Option<String> {
    let clean = channel_display_name
        .map(sanitize_terminal_text)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())?;
    Some(match channel_type {
        Some("O") => format!("#{clean}"),
        Some("P") => format!("🔒 {clean}"),
        _ => clean,
    })
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::models::{channel::Channel, post::Post, user::User};
    use kerm_tui::{Theme, ThemePreset};
    use ratatui::{Terminal, backend::TestBackend, style::Color, text::Line};
    use serde_json::json;
    use uuid::Uuid;

    use super::append_permalink_embeds;
    use crate::{
        format::{format_date, format_hhmm},
        state::{AppState, LoadStatus},
        ui::{
            draw,
            message_item::{Gutter, post_has_renderable_extras},
        },
    };

    fn render_screen(
        state: &AppState,
        width: u16,
        height: u16,
    ) -> Result<String, std::convert::Infallible> {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend)?;
        terminal.draw(|frame| draw(frame, state))?;
        Ok((0..height)
            .map(|y| {
                (0..width)
                    .map(|x| terminal.backend().buffer()[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n"))
    }

    fn setup_state_with_post(
        theme: Theme,
        users: Vec<User>,
        post: Post,
    ) -> Result<AppState, serde_json::Error> {
        let mut state = AppState::new(ThemePreset::Charm);
        state.theme = theme;
        let ch: Channel = serde_json::from_value(json!({
            "id": post.channel_id,
            "team_id": Uuid::from_u128(100),
            "type": "O",
            "display_name": "general",
            "name": "general"
        }))?;
        state.active_channel_id = Some(ch.id);
        state.channels = vec![ch];
        for user in users {
            state.users.insert(user.id, user);
        }
        state.stream.posts = vec![post];
        state.stream.posts_revision = 1;
        state.load_status = LoadStatus::Ready;
        state.rebuild_sidebar();
        Ok(state)
    }

    fn post_with_embeds(
        user_id: Uuid,
        message: &str,
        embeds: &serde_json::Value,
    ) -> Result<Post, serde_json::Error> {
        serde_json::from_value(json!({
            "id": Uuid::from_u128(2),
            "channel_id": Uuid::from_u128(1),
            "user_id": user_id,
            "message": message,
            "create_at": 1_765_026_100_000_u64,
            "metadata": { "embeds": embeds }
        }))
    }

    fn render_card_lines(
        post: &Post,
        state: &AppState,
        bar_color: Color,
    ) -> (Vec<Line<'static>>, String) {
        let mut lines = Vec::new();
        let gutter = Gutter {
            glyph: "  ▎ ",
            color: bar_color,
        };
        append_permalink_embeds(&mut lines, &post.permalink_embeds(), gutter, 60, state);
        let text = lines
            .iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.as_ref()))
            .collect();
        (lines, text)
    }

    fn quoted_post_embed(
        id: u128,
        channel: Option<(&str, &str)>,
        post: &serde_json::Value,
    ) -> serde_json::Value {
        let (name, kind) = channel.unwrap_or(("", ""));
        json!({
            "type": "permalink",
            "data": {
                "post_id": Uuid::from_u128(id),
                "channel_display_name": name,
                "channel_type": kind,
                "post": post
            }
        })
    }

    #[test]
    fn renders_standard_permalink_quote_card_at_80x24_and_120x36()
    -> Result<(), Box<dyn std::error::Error>> {
        let _locale = crate::i18n::TestLocaleGuard::set("en");
        let alice_id = Uuid::from_u128(10);
        let bob_id = Uuid::from_u128(20);
        let quoted_ts = 1_765_026_000_000_u64;
        let alice: User =
            serde_json::from_value(json!({ "id": alice_id, "user_id": 1, "username": "alice" }))?;
        let bob: User =
            serde_json::from_value(json!({ "id": bob_id, "user_id": 2, "username": "bob" }))?;
        let post = post_with_embeds(
            alice_id,
            "Check this release note:",
            &json!([{
                "type": "permalink",
                "data": {
                    "post_id": Uuid::from_u128(3),
                    "team_name": "acme",
                    "channel_id": Uuid::from_u128(4),
                    "channel_display_name": "Releases",
                    "channel_type": "O",
                    "post": {
                        "id": Uuid::from_u128(3),
                        "channel_id": Uuid::from_u128(4),
                        "user_id": bob_id,
                        "message": "Release **v0.2.0** is live!",
                        "create_at": quoted_ts
                    }
                }
            }]),
        )?;

        let state = setup_state_with_post(
            Theme::from_preset(ThemePreset::Charm),
            vec![alice, bob],
            post,
        )?;
        let expected_footer = format!(
            "#Releases · {} {}",
            format_date(quoted_ts),
            format_hhmm(quoted_ts)
        );

        for (w, h) in [(80, 24), (120, 36)] {
            let out = render_screen(&state, w, h)?;
            assert!(out.contains("bob"), "missing quoted author at {w}x{h}");
            assert!(out.contains("Release v0.2.0 is live!"));
            assert!(out.contains(&expected_footer));
        }
        Ok(())
    }

    #[test]
    fn renders_quoted_webhook_post_with_bot_badge_and_attachment_summary_fallback()
    -> Result<(), Box<dyn std::error::Error>> {
        let _locale = crate::i18n::TestLocaleGuard::set("en");
        let ch_id = Uuid::from_u128(1);
        let creator_id = Uuid::from_u128(10);
        let post: Post = serde_json::from_value(json!({
            "id": Uuid::from_u128(2),
            "channel_id": ch_id,
            "user_id": creator_id,
            "message": "Look at this alert:",
            "create_at": 1_765_026_100_000_u64,
            "metadata": {
                "embeds": [{
                    "type": "permalink",
                    "data": {
                        "post_id": Uuid::from_u128(3),
                        "channel_display_name": "ops-private",
                        "channel_type": "P",
                        "post": {
                            "id": Uuid::from_u128(3),
                            "channel_id": Uuid::from_u128(4),
                            "user_id": creator_id,
                            "message": "",
                            "create_at": 1_765_026_000_000_u64,
                            "props": {
                                "from_webhook": "true",
                                "override_username": "deploy-bot",
                                "attachments": [{
                                    "title": "Deployment succeeded on prod"
                                }]
                            }
                        }
                    }
                }]
            }
        }))?;

        let state = setup_state_with_post(Theme::from_preset(ThemePreset::Charm), vec![], post)?;
        let out = render_screen(&state, 100, 24)?;
        assert!(out.contains("deploy-bot"));
        assert!(out.contains("BOT"));
        assert!(out.contains("Deployment succeeded on prod"));
        assert!(out.contains('🔒'));
        assert!(out.contains("ops-private"));
        Ok(())
    }

    #[test]
    fn truncates_multiline_quoted_body_to_three_lines_with_ellipsis()
    -> Result<(), serde_json::Error> {
        let state = AppState::new(ThemePreset::Charm);
        let post: Post = serde_json::from_value(json!({
            "id": Uuid::from_u128(1),
            "channel_id": Uuid::from_u128(2),
            "user_id": Uuid::from_u128(3),
            "message": "link",
            "create_at": 1_765_026_100_000_u64,
            "metadata": {
                "embeds": [{
                    "type": "permalink",
                    "data": {
                        "post_id": Uuid::from_u128(4),
                        "channel_display_name": "dev",
                        "channel_type": "O",
                        "post": {
                            "id": Uuid::from_u128(4),
                            "channel_id": Uuid::from_u128(2),
                            "user_id": Uuid::from_u128(3),
                            "message": "- Line one\n- Line two\n- Line three\n- Line four hidden\n- Line five hidden",
                            "create_at": 1_765_026_000_000_u64
                        }
                    }
                }]
            }
        }))?;

        let mut lines: Vec<Line<'static>> = Vec::new();
        let gutter = Gutter {
            glyph: "  ▎ ",
            color: Color::White,
        };
        append_permalink_embeds(&mut lines, &post.permalink_embeds(), gutter, 50, &state);

        // 1 header + 3 capped body lines + 1 footer = 5 lines total.
        assert_eq!(lines.len(), 5);
        let row_texts: Vec<String> = lines
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect();
        assert!(row_texts[1].contains("Line one"));
        assert!(row_texts[2].contains("Line two"));
        assert!(row_texts[3].contains("Line three…"));
        assert!(!row_texts.join("\n").contains("Line four"));
        Ok(())
    }

    #[test]
    fn renders_deleted_and_file_only_quoted_posts_localized() -> Result<(), serde_json::Error> {
        let _locale = crate::i18n::TestLocaleGuard::set("en");
        let state = AppState::new(ThemePreset::Charm);
        let deleted = quoted_post_embed(
            10,
            None,
            &json!({
                "id": Uuid::from_u128(10), "channel_id": Uuid::from_u128(2),
                "user_id": Uuid::from_u128(3), "message": "Secret deleted text",
                "create_at": 1_765_026_000_000_u64, "delete_at": 1_765_026_050_000_u64
            }),
        );
        let files_only = quoted_post_embed(
            11,
            None,
            &json!({
                "id": Uuid::from_u128(11), "channel_id": Uuid::from_u128(2),
                "user_id": Uuid::from_u128(3), "message": "",
                "create_at": 1_765_026_000_000_u64,
                "metadata": { "files": [{ "id": "f1", "name": "a.png" }, { "id": "f2", "name": "b.pdf" }] }
            }),
        );
        let post = post_with_embeds(Uuid::from_u128(3), "links", &json!([deleted, files_only]))?;
        let (_, rendered) = render_card_lines(&post, &state, Color::White);
        assert!(rendered.contains("(Original message deleted)"));
        assert!(!rendered.contains("Secret deleted text"));
        assert!(rendered.contains("2 attached files"));
        Ok(())
    }

    #[test]
    fn enforces_single_level_recursion_sanitizes_ansi_and_respects_no_color()
    -> Result<(), serde_json::Error> {
        let mut state = AppState::new(ThemePreset::Charm);
        state.theme = Theme::monochrome();
        let level2 = quoted_post_embed(
            5,
            Some(("deep", "O")),
            &json!({
                "id": Uuid::from_u128(5), "channel_id": Uuid::from_u128(2),
                "user_id": Uuid::from_u128(3), "message": "LEVEL_2_MUST_NOT_RENDER",
                "create_at": 1_765_026_000_000_u64
            }),
        );
        let level1 = quoted_post_embed(
            4,
            Some(("evil\x1b[31m-chan\x07", "O")),
            &json!({
                "id": Uuid::from_u128(4), "channel_id": Uuid::from_u128(2),
                "user_id": Uuid::from_u128(3), "message": "Level 1 \x1b]52;c;ZGF0YQ==\x07safe",
                "create_at": 1_765_026_000_000_u64, "metadata": { "embeds": [level2] }
            }),
        );
        let post = post_with_embeds(Uuid::from_u128(3), "outer", &json!([level1]))?;
        let (lines, rendered) = render_card_lines(&post, &state, Color::Reset);
        assert!(rendered.contains("Level 1 safe"));
        assert!(rendered.contains("#evil-chan"));
        assert!(!rendered.contains("LEVEL_2_MUST_NOT_RENDER"));
        assert!(!rendered.contains('\x1b') && !rendered.contains('\x07'));
        assert!(lines.iter().all(|l| {
            l.spans
                .get(1)
                .is_some_and(|s| s.style.fg == Some(Color::Reset))
        }));
        Ok(())
    }

    #[test]
    fn redacted_permalink_embed_does_not_count_as_renderable_extra() -> Result<(), serde_json::Error>
    {
        let post: Post = serde_json::from_value(json!({
            "id": Uuid::from_u128(1),
            "channel_id": Uuid::from_u128(2),
            "user_id": Uuid::from_u128(3),
            "message": "",
            "create_at": 1_765_026_100_000_u64,
            "metadata": {
                "embeds": [{
                    "type": "permalink",
                    "data": {
                        "post_id": Uuid::from_u128(9),
                        "post": null
                    }
                }]
            }
        }))?;
        assert!(!post_has_renderable_extras(&post));
        Ok(())
    }

    #[test]
    fn footer_preserves_timestamp_and_ellipsizes_long_channel_on_narrow_width() {
        let ts = "2026-12-11 14:23";
        let long_channel =
            Some("#very-long-production-deployment-notifications-channel".to_owned());

        let narrow = super::format_footer_text(long_channel.clone(), ts, 36);
        assert!(narrow.ends_with(&format!(" · {ts}")));
        assert!(narrow.contains('…'));
        assert!(ratatui::text::Span::raw(&narrow).width() <= 36);

        let ultra_narrow = super::format_footer_text(long_channel, ts, 18);
        assert_eq!(ultra_narrow, ts);
    }

    #[test]
    fn permalink_card_preserves_single_newlines_on_distinct_rows()
    -> Result<(), Box<dyn std::error::Error>> {
        let author_id = Uuid::from_u128(10);
        let author: User =
            serde_json::from_value(json!({ "id": author_id, "user_id": 10, "username": "alice" }))?;
        let embed = json!({
            "type": "permalink",
            "data": {
                "post_id": Uuid::from_u128(50),
                "channel_display_name": "general",
                "channel_type": "O",
                "post": {
                    "id": Uuid::from_u128(50),
                    "channel_id": Uuid::from_u128(2),
                    "user_id": author.id,
                    "message": "QUOTE_A\nQUOTE_B\nQUOTE_C",
                    "create_at": 1_765_026_000_000_u64,
                }
            }
        });
        let post = post_with_embeds(author.id, "see quote", &json!([embed]))?;
        let state =
            setup_state_with_post(Theme::from_preset(ThemePreset::Charm), vec![author], post)?;

        let out = render_screen(&state, 80, 24)?;
        assert!(
            !out.contains("QUOTE_A QUOTE_B"),
            "permalink single newlines collapsed:\n{out}"
        );
        let quote_rows: Vec<&str> = out.lines().filter(|row| row.contains("QUOTE_")).collect();
        assert_eq!(quote_rows.len(), 3, "expected 3 quote rows:\n{out}");
        assert!(quote_rows[0].contains("QUOTE_A"));
        assert!(quote_rows[1].contains("QUOTE_B"));
        assert!(quote_rows[2].contains("QUOTE_C"));
        Ok(())
    }

    #[test]
    fn permalink_card_omits_gutter_glyphs_on_hard_wrapped_url_continuation()
    -> Result<(), serde_json::Error> {
        let state = AppState::new(ThemePreset::Charm);
        let long_url = "https://example.com/very/long/quoted/path/exceeding/card/width/cleanly";
        let embed = quoted_post_embed(
            60,
            Some(("dev", "O")),
            &json!({
                "id": Uuid::from_u128(60),
                "channel_id": Uuid::from_u128(2),
                "user_id": Uuid::from_u128(3),
                "message": long_url,
                "create_at": 1_765_026_000_000_u64,
            }),
        );
        let post = post_with_embeds(Uuid::from_u128(3), "see link", &json!([embed]))?;
        let mut lines = Vec::new();
        let gutter = Gutter {
            glyph: "  ▎ ",
            color: Color::White,
        };
        append_permalink_embeds(&mut lines, &post.permalink_embeds(), gutter, 36, &state);
        let row_texts: Vec<String> = lines
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect();
        // Header + 2 URL rows (first with gutter+bar, second hard continuation with 6 spaces) + footer.
        assert!(
            row_texts[1].starts_with("  ▎ ┃ https://example.com"),
            "unexpected first URL row: {row_texts:?}"
        );
        assert!(
            row_texts[2].starts_with("      ")
                && !row_texts[2].contains('▎')
                && !row_texts[2].contains('┃'),
            "hard-wrapped URL continuation in permalink card must use plain spaces: {row_texts:?}"
        );
        Ok(())
    }
}
