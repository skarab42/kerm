//! Row description and formatting helpers for [`super::render`].

use kerm_chat_api::models::post::{FileInfo, PermalinkEmbed};
use kerm_chat_core::attachments::{
    CollapsiblePostItem, InlineImageEntry, PermalinkTarget, is_image_file, is_text_file,
    markdown_image_label,
};
use kerm_tui::{Theme, shorten_url_display, truncate_middle};
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use crate::{
    format::sanitize_terminal_text,
    i18n::format_byte_size,
    state::{AppState, PostPickerItem},
    ui::{
        message_item::resolve_author, permalink_card::format_channel_label,
        sidebar::truncate_to_width,
    },
};

#[derive(Clone, Copy)]
enum TruncationMode {
    End,
    Middle,
    Url,
}

struct ItemRow {
    icon: &'static str,
    primary: String,
    meta: Option<String>,
    truncation: TruncationMode,
    meta_as_url: bool,
}

pub(super) fn item_row_line(
    item: &PostPickerItem,
    selected: bool,
    width: usize,
    state: &AppState,
) -> Line<'static> {
    let row = describe_item(item, state);
    format_picker_row(&row, selected, width, &state.theme)
}

fn describe_item(item: &PostPickerItem, state: &AppState) -> ItemRow {
    match item {
        PostPickerItem::File(file) => describe_file(file),
        PostPickerItem::Link { label, url } => describe_link(label.as_deref(), url),
        PostPickerItem::Permalink(target) => describe_permalink_target(target, state),
        PostPickerItem::CodeBlock {
            index,
            language,
            preview,
            line_count,
            ..
        } => describe_code_block(*index, language.as_deref(), preview, *line_count),
        PostPickerItem::CollapsibleMedia { item, expanded, .. } => {
            describe_collapsible_media(item, *expanded, state)
        }
    }
}

fn describe_collapsible_media(
    item: &CollapsiblePostItem,
    expanded: bool,
    state: &AppState,
) -> ItemRow {
    let meta = if expanded {
        t!("post_items_picker.state_expanded").into_owned()
    } else {
        t!("post_items_picker.state_collapsed").into_owned()
    };
    match item {
        CollapsiblePostItem::Embed { title } => ItemRow {
            icon: if expanded { "▾ 🔗" } else { "▸ 🔗" },
            primary: sanitize_terminal_text(title),
            meta: Some(meta),
            truncation: TruncationMode::End,
            meta_as_url: false,
        },
        CollapsiblePostItem::Image(img) => {
            let decoded_dims = match state.inline_images.get(&img.url) {
                Some(InlineImageEntry::Ready(frame)) => Some((frame.width, frame.height)),
                _ => None,
            };
            ItemRow {
                icon: if expanded { "▾ 🖼" } else { "▸ 🖼" },
                primary: markdown_image_label(img, decoded_dims),
                meta: Some(meta),
                truncation: TruncationMode::End,
                meta_as_url: false,
            }
        }
    }
}

fn describe_code_block(
    index: usize,
    language: Option<&str>,
    preview: &str,
    line_count: usize,
) -> ItemRow {
    let clean_lang = language
        .map(sanitize_terminal_text)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let clean_preview = sanitize_terminal_text(preview).trim().to_owned();
    let header = clean_lang.map_or_else(|| format!("#{index}"), |lang| format!("#{index} {lang}"));
    let primary = if clean_preview.is_empty() {
        header
    } else {
        format!("{header} · {clean_preview}")
    };
    let meta = if line_count == 1 {
        t!("post_items_picker.line_one").into_owned()
    } else {
        t!("post_items_picker.lines_many", count = line_count).into_owned()
    };
    ItemRow {
        icon: "💻",
        primary,
        meta: Some(meta),
        truncation: TruncationMode::End,
        meta_as_url: false,
    }
}

fn describe_file(file: &FileInfo) -> ItemRow {
    let icon = if is_image_file(file) {
        "🖼️"
    } else if is_text_file(file) {
        "📄"
    } else {
        "📎"
    };
    ItemRow {
        icon,
        primary: sanitize_terminal_text(&file.name),
        meta: file.size.map(format_byte_size),
        truncation: TruncationMode::Middle,
        meta_as_url: false,
    }
}

fn describe_link(label: Option<&str>, url: &str) -> ItemRow {
    let clean_url = sanitize_terminal_text(url);
    let clean_label = label
        .map(sanitize_terminal_text)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    match clean_label {
        Some(title) => {
            let meta = extract_url_host(&clean_url)
                .map(str::to_owned)
                .unwrap_or(clean_url);
            ItemRow {
                icon: "🔗",
                primary: title,
                meta: Some(meta),
                truncation: TruncationMode::End,
                meta_as_url: true,
            }
        }
        None => ItemRow {
            icon: "🔗",
            primary: clean_url,
            meta: None,
            truncation: TruncationMode::Url,
            meta_as_url: false,
        },
    }
}

fn describe_permalink_target(target: &PermalinkTarget, state: &AppState) -> ItemRow {
    match target {
        PermalinkTarget::Embed(embed) => describe_permalink(embed, state),
        PermalinkTarget::PostId { post_id, url } => {
            let clean_url = sanitize_terminal_text(url);
            let id_str = post_id.to_string();
            let short_id = id_str.split('-').next().unwrap_or(&id_str);
            ItemRow {
                icon: "💬",
                primary: format!("/pl/{short_id}"),
                meta: extract_url_host(&clean_url).map(str::to_owned),
                truncation: TruncationMode::End,
                meta_as_url: true,
            }
        }
    }
}

fn describe_permalink(embed: &PermalinkEmbed, state: &AppState) -> ItemRow {
    let author = resolve_author(&embed.post, state).name;
    let snippet = permalink_snippet(embed);
    let primary = if snippet.is_empty() {
        author
    } else {
        format!("{author}: {snippet}")
    };
    let meta = format_channel_label(
        embed.channel_display_name.as_deref(),
        embed.channel_type.as_deref(),
    );
    ItemRow {
        icon: "💬",
        primary,
        meta,
        truncation: TruncationMode::End,
        meta_as_url: false,
    }
}

fn permalink_snippet(embed: &PermalinkEmbed) -> String {
    if embed.post.delete_at.is_some_and(|ts| ts > 0) {
        return t!("messages.permalink_deleted").into_owned();
    }
    if let Some(first_line) = embed
        .post
        .message
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
    {
        return sanitize_terminal_text(first_line);
    }
    if let Some(summary) = embed.post.fallback_summary() {
        return sanitize_terminal_text(&summary);
    }
    let file_count = embed.post.metadata.as_ref().map_or(0, |m| m.files.len());
    match file_count {
        0 => String::new(),
        1 => t!("messages.permalink_file_one").into_owned(),
        count => t!("messages.permalink_files_many", count = count).into_owned(),
    }
}

fn extract_url_host(url: &str) -> Option<&str> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#']).next()?;
    (!host.is_empty()).then_some(host)
}

fn format_picker_row(row: &ItemRow, selected: bool, width: usize, theme: &Theme) -> Line<'static> {
    let marker = if selected { "▸ " } else { "  " };
    let prefix = format!("{marker}{} ", row.icon);
    let prefix_w = Span::raw(&prefix).width();
    let label_style = if selected {
        theme.selection_style().add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text)
    };

    let mut suffix = row.meta.as_deref().map_or_default(|m| format!("  {m}"));
    let max_suffix_w = width / 3;
    if Span::raw(&suffix).width() > max_suffix_w {
        suffix = if max_suffix_w >= 6 {
            let raw_meta = row.meta.as_deref().unwrap_or_default();
            let clipped = if row.meta_as_url {
                shorten_url_display(raw_meta, max_suffix_w - 2)
            } else {
                truncate_to_width(raw_meta, max_suffix_w - 2)
            };
            format!("  {clipped}")
        } else {
            String::new()
        };
    }

    let suffix_w = Span::raw(&suffix).width();
    let primary_budget = width.saturating_sub(prefix_w + suffix_w);
    let display = match row.truncation {
        TruncationMode::End => truncate_to_width(&row.primary, primary_budget),
        TruncationMode::Middle => truncate_middle(&row.primary, primary_budget),
        TruncationMode::Url => shorten_url_display(&row.primary, primary_budget),
    };

    let mut spans = vec![Span::styled(format!("{prefix}{display}"), label_style)];
    if !suffix.is_empty() {
        spans.push(Span::styled(suffix, Style::default().fg(theme.text_muted)));
    }
    Line::from(spans)
}
