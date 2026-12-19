//! Rendering for [`render_update_modal`] and [`render_whats_new_modal`].

use kerm_core::{InstallOrigin, ReleaseInfo};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span, Text},
    widgets::{Padding, Paragraph, Wrap},
};

use super::{
    UpdateModalLabels, UpdateModalLayout, UpdateModalPhase, UpdateModalState, WhatsNewModalLabels,
    WhatsNewModalState, render_markdown_body,
};
use crate::{
    CommonGlobalAction, CommonKeymap, CommonNavAction, ModalFrame, ModalFrameSpec, Theme,
    build_help_bar_line, modal_footer_key_rect, render_modal_frame_with_padding,
    sanitize_terminal_text, spinner_glyph,
};

const MODAL_SIZE: (u16, u16) = (76, 22);

struct FooterSpec<'a> {
    scroll: &'a str,
    install: Option<&'a str>,
    close: &'a str,
}

struct ModalShell<'a> {
    title: &'a str,
    scroll: u16,
    footer: FooterSpec<'a>,
}

/// Renders the centered, scrollable `/update` modal across all workflow phases.
pub fn render_update_modal(
    frame: &mut Frame<'_>,
    area: Rect,
    content: (&UpdateModalState, u8),
    labels: &UpdateModalLabels<'_>,
    ctx: (&Theme, &CommonKeymap),
) -> UpdateModalLayout {
    let (state, spinner_frame) = content;
    let (theme, common) = ctx;
    let shell = ModalShell {
        title: labels.title,
        scroll: state.scroll,
        footer: FooterSpec {
            scroll: labels.scroll,
            install: state.can_install().then_some(labels.install),
            close: labels.close,
        },
    };
    render_scrollable_modal_shell(frame, area, &shell, (theme, common), |width| {
        build_update_body(&state.phase, spinner_frame, labels, theme, width)
    })
}

/// Renders the centered, scrollable post-update "What's new" Markdown changelog modal.
pub fn render_whats_new_modal(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &WhatsNewModalState,
    labels: &WhatsNewModalLabels<'_>,
    ctx: (&Theme, &CommonKeymap),
) -> UpdateModalLayout {
    let (theme, common) = ctx;
    let shell = ModalShell {
        title: labels.title,
        scroll: state.scroll,
        footer: FooterSpec {
            scroll: labels.scroll,
            install: None,
            close: labels.close,
        },
    };
    render_scrollable_modal_shell(frame, area, &shell, (theme, common), |width| {
        build_whats_new_body(state, theme, width)
    })
}

fn render_scrollable_modal_shell(
    frame: &mut Frame<'_>,
    area: Rect,
    shell: &ModalShell<'_>,
    ctx: (&Theme, &CommonKeymap),
    build_body: impl FnOnce(u16) -> Text<'static>,
) -> UpdateModalLayout {
    let (theme, common) = ctx;
    let ModalFrame { outer, inner } = render_modal_frame_with_padding(
        frame,
        area,
        ModalFrameSpec {
            size: MODAL_SIZE,
            padding: Padding::new(2, 2, 1, 0),
            title: shell.title,
            border_style: None,
        },
        theme,
    );

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(4),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(inner);

    let body_text = build_body(chunks[0].width);
    let paragraph = Paragraph::new(body_text).wrap(Wrap { trim: false });
    let total_rows = u16::try_from(paragraph.line_count(chunks[0].width)).unwrap_or(u16::MAX);
    let max_scroll = total_rows.saturating_sub(chunks[0].height);
    frame.render_widget(
        paragraph.scroll((shell.scroll.min(max_scroll), 0)),
        chunks[0],
    );

    let (owned_bindings, close_key) = build_footer_bindings(common, &shell.footer, max_scroll > 0);
    let bindings: Vec<(&str, &str)> = owned_bindings
        .iter()
        .map(|(k, v)| (k.as_str(), *v))
        .collect();
    let cancel_btn = close_key
        .as_deref()
        .and_then(|key| modal_footer_key_rect(chunks[2], &bindings, key));
    frame.render_widget(
        Paragraph::new(build_help_bar_line(&bindings, theme)),
        chunks[2],
    );

    UpdateModalLayout {
        modal: outer,
        max_scroll,
        cancel_btn,
    }
}

fn build_update_body(
    phase: &UpdateModalPhase,
    spinner_frame: u8,
    labels: &UpdateModalLabels<'_>,
    theme: &Theme,
    width: u16,
) -> Text<'static> {
    let glyph = spinner_glyph(usize::from(spinner_frame));
    match phase {
        UpdateModalPhase::Checking => spinner_line(glyph, labels.checking, theme).into(),
        UpdateModalPhase::UpToDate { current } => {
            up_to_date_body(current, labels.up_to_date, theme)
        }
        UpdateModalPhase::Available {
            current,
            release,
            origin,
        } => available_body((current, release, *origin), labels, theme, width),
        UpdateModalPhase::Installing { target_version } => {
            installing_body(glyph, target_version, labels.installing, theme)
        }
        UpdateModalPhase::Installed { version } => {
            installed_body(version, labels.installed_notice, theme)
        }
        UpdateModalPhase::Error { message } => error_body(message, theme),
    }
}

fn build_whats_new_body(state: &WhatsNewModalState, theme: &Theme, width: u16) -> Text<'static> {
    let mut lines = vec![
        Line::from(Span::styled(
            format!("v{}", sanitize_terminal_text(&state.version)),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        )),
        Line::raw(""),
    ];
    lines.extend(render_markdown_body(&state.body, theme, Some(width)).lines);
    Text::from(lines)
}

fn spinner_line(glyph: &str, label: &str, theme: &Theme) -> Line<'static> {
    Line::from(vec![
        Span::styled(
            format!("{glyph} "),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            sanitize_terminal_text(label),
            Style::default().fg(theme.text),
        ),
    ])
}

fn up_to_date_body(current: &str, label: &str, theme: &Theme) -> Text<'static> {
    Text::from(vec![Line::from(vec![
        Span::styled(
            "✓ ",
            Style::default()
                .fg(theme.status_online)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            sanitize_terminal_text(label),
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!(" (v{})", sanitize_terminal_text(current)),
            Style::default().fg(theme.text_muted),
        ),
    ])])
}

fn available_body(
    info: (&str, &ReleaseInfo, InstallOrigin),
    labels: &UpdateModalLabels<'_>,
    theme: &Theme,
    width: u16,
) -> Text<'static> {
    let (current, release, origin) = info;
    let mut lines = vec![Line::from(vec![
        Span::styled(
            sanitize_terminal_text(labels.available_header),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::styled(
            format!("v{}", sanitize_terminal_text(current)),
            Style::default().fg(theme.text_muted),
        ),
        Span::styled(" → ", Style::default().fg(theme.accent_secondary)),
        Span::styled(
            format!("v{}", sanitize_terminal_text(&release.version)),
            Style::default()
                .fg(theme.status_online)
                .add_modifier(Modifier::BOLD),
        ),
    ])];

    if !origin.can_self_update() && !labels.managed_hint.trim().is_empty() {
        lines.push(Line::raw(""));
        lines.push(Line::from(Span::styled(
            sanitize_terminal_text(labels.managed_hint),
            Style::default()
                .fg(theme.status_away)
                .add_modifier(Modifier::BOLD),
        )));
    }

    if !release.body.trim().is_empty() {
        lines.push(Line::raw(""));
        lines.extend(render_markdown_body(&release.body, theme, Some(width)).lines);
    }

    Text::from(lines)
}

fn installing_body(glyph: &str, target_version: &str, label: &str, theme: &Theme) -> Text<'static> {
    let mut line = spinner_line(glyph, label, theme);
    line.spans.push(Span::styled(
        format!(" (v{})", sanitize_terminal_text(target_version)),
        Style::default().fg(theme.text_muted),
    ));
    Text::from(vec![line])
}

fn installed_body(version: &str, notice: &str, theme: &Theme) -> Text<'static> {
    let mut lines = vec![Line::from(vec![
        Span::styled(
            "✓ ",
            Style::default()
                .fg(theme.status_online)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            sanitize_terminal_text(notice),
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
        ),
    ])];
    let version_tag = format!("v{}", sanitize_terminal_text(version));
    if !notice.contains(&version_tag) {
        lines.push(Line::from(Span::styled(
            version_tag,
            Style::default().fg(theme.text_muted),
        )));
    }
    Text::from(lines)
}

fn error_body(message: &str, theme: &Theme) -> Text<'static> {
    Text::from(vec![Line::from(vec![
        Span::styled(
            "✕ ",
            Style::default()
                .fg(theme.error)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            sanitize_terminal_text(message),
            Style::default().fg(theme.error),
        ),
    ])])
}

fn scroll_cue(common: &CommonKeymap) -> Option<String> {
    let up = common.nav.primary_key(CommonNavAction::MoveUp);
    let down = common.nav.primary_key(CommonNavAction::MoveDown);
    match (up, down) {
        (Some(u), Some(d)) if u == "↑" && d == "↓" => Some("↑/↓".to_owned()),
        (Some(u), Some(d)) => Some(format!("{u}/{d}")),
        (Some(u), None) => Some(u),
        (None, Some(d)) => Some(d),
        (None, None) => None,
    }
}

fn build_footer_bindings<'a>(
    common: &CommonKeymap,
    footer: &FooterSpec<'a>,
    scrollable: bool,
) -> (Vec<(String, &'a str)>, Option<String>) {
    let mut bindings = Vec::with_capacity(3);
    if scrollable && let Some(cue) = scroll_cue(common) {
        bindings.push((cue, footer.scroll));
    }
    if let Some(install_label) = footer.install
        && let Some(confirm) = common.nav.primary_key(CommonNavAction::Confirm)
    {
        bindings.push((confirm, install_label));
    }
    let close_key = common
        .global
        .primary_key(CommonGlobalAction::Dismiss)
        .or_else(|| common.nav.primary_key(CommonNavAction::Cancel));
    if let Some(close) = &close_key {
        bindings.push((close.clone(), footer.close));
    }
    (bindings, close_key)
}
