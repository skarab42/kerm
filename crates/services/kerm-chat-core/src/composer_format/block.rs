//! Block-level Markdown formatting transforms (fenced code blocks and line-prefix toggles).

use super::{
    FormatEdit, TextPos, build_string_from_slices, clamp_pos, flat_char_to_pos, pos_to_flat_char,
};

#[derive(Debug, Clone, Copy)]
pub(super) enum LinePrefixKind {
    Ordered,
    Unordered,
    Blockquote,
}

#[derive(Debug, Clone, Copy)]
enum ColDelta {
    Add(usize),
    Remove(usize),
}

fn is_fence_open(line: &str) -> bool {
    line.trim().starts_with("```")
}

fn is_fence_close(line: &str) -> bool {
    line.trim() == "```"
}

pub(super) fn apply_fenced_code(lines: &[String], start: TextPos, end: TextPos) -> FormatEdit {
    let eff_er = if end.1 == 0 && end.0 > start.0 {
        end.0 - 1
    } else {
        end.0
    };

    if let Some(edit) = try_unwrap_outer_fence(lines, start, end, eff_er) {
        return edit;
    }
    if let Some(edit) = try_unwrap_inner_fence(lines, start, end, eff_er) {
        return edit;
    }
    wrap_fenced_code(lines, start, end)
}

pub(super) fn try_unwrap_outer_fence(
    lines: &[String],
    (sr, sc): TextPos,
    (er, ec): TextPos,
    eff_er: usize,
) -> Option<FormatEdit> {
    if sr == 0
        || eff_er + 1 >= lines.len()
        || !is_fence_open(&lines[sr - 1])
        || !is_fence_close(&lines[eff_er + 1])
    {
        return None;
    }
    let mut out = lines.to_vec();
    out.remove(eff_er + 1);
    out.remove(sr - 1);
    let new_start = clamp_pos(&out, (sr - 1, sc));
    let raw_end = if er > out.len() {
        let last_row = eff_er - 1;
        (last_row, out[last_row].chars().count())
    } else {
        (er - 1, ec)
    };
    let new_end = clamp_pos(&out, raw_end);
    Some(FormatEdit {
        text: out.join("\n"),
        cursor: new_end,
        selection: (new_start != new_end).then_some((new_start, new_end)),
    })
}

fn try_unwrap_inner_fence(
    lines: &[String],
    (sr, sc): TextPos,
    (er, ec): TextPos,
    eff_er: usize,
) -> Option<FormatEdit> {
    let end_covers_close = ec == 0 || ec == lines[er].chars().count();
    if sc != 0
        || eff_er <= sr
        || !end_covers_close
        || !is_fence_open(&lines[sr])
        || !is_fence_close(&lines[eff_er])
    {
        return None;
    }
    let mut out = lines.to_vec();
    out.remove(eff_er);
    out.remove(sr);
    if out.is_empty() {
        return Some(FormatEdit {
            text: String::new(),
            cursor: (0, 0),
            selection: None,
        });
    }
    if eff_er == sr + 1 {
        let row = sr.min(out.len().saturating_sub(1));
        return Some(FormatEdit {
            text: out.join("\n"),
            cursor: (row, 0),
            selection: None,
        });
    }
    let new_er = eff_er - 2;
    let new_end = (new_er, out[new_er].chars().count());
    Some(FormatEdit {
        text: out.join("\n"),
        cursor: new_end,
        selection: ((sr, 0) != new_end).then_some(((sr, 0), new_end)),
    })
}

fn wrap_fenced_code(lines: &[String], start: TextPos, end: TextPos) -> FormatEdit {
    let joined = lines.join("\n");
    let chars: Vec<char> = joined.chars().collect();
    let f_start = pos_to_flat_char(lines, start);
    let mut f_end = pos_to_flat_char(lines, end);
    if end.1 == 0 && end.0 > start.0 && f_end > f_start {
        f_end -= 1;
    }
    let open: Vec<char> = "```\n".chars().collect();
    let close: Vec<char> = "\n```".chars().collect();
    let text = build_string_from_slices(&[
        &chars[..f_start],
        &open,
        &chars[f_start..f_end],
        &close,
        &chars[f_end..],
    ]);
    let new_start = flat_char_to_pos(&text, f_start + open.len());
    let new_end = flat_char_to_pos(&text, f_end + open.len());
    FormatEdit {
        text,
        cursor: new_end,
        selection: (new_start != new_end).then_some((new_start, new_end)),
    }
}

fn ordered_list_prefix_len(line: &str) -> Option<usize> {
    let digit_len = line.bytes().take_while(u8::is_ascii_digit).count();
    (digit_len > 0 && line[digit_len..].starts_with(". ")).then_some(digit_len + 2)
}

fn ordered_list_number(line: &str) -> Option<u64> {
    let digit_len = line.bytes().take_while(u8::is_ascii_digit).count();
    if digit_len == 0 || !line[digit_len..].starts_with(". ") {
        return None;
    }
    line[..digit_len].parse::<u64>().ok()
}

fn line_prefix_len(line: &str, kind: LinePrefixKind) -> Option<usize> {
    match kind {
        LinePrefixKind::Ordered => ordered_list_prefix_len(line),
        LinePrefixKind::Unordered => line.starts_with("- ").then_some(2),
        LinePrefixKind::Blockquote => line.starts_with("> ").then_some(2),
    }
}

pub(super) fn apply_line_prefix(
    mut lines: Vec<String>,
    cursor: TextPos,
    selection: Option<(TextPos, TextPos)>,
    kind: LinePrefixKind,
) -> FormatEdit {
    let (first_row, last_row) = target_row_range(cursor, selection);
    let all_prefixed = (first_row..=last_row).all(|r| line_prefix_len(&lines[r], kind).is_some());
    let mut deltas = vec![ColDelta::Add(0); lines.len()];

    if all_prefixed {
        remove_prefixes(&mut lines, first_row..=last_row, kind, &mut deltas);
    } else {
        add_prefixes(&mut lines, first_row, last_row, kind, &mut deltas);
    }

    let new_cursor = adjust_pos(cursor, &deltas, &lines);
    let new_selection = selection.and_then(|(s, e)| {
        let ns = adjust_pos(s, &deltas, &lines);
        let ne = adjust_pos(e, &deltas, &lines);
        (ns != ne).then_some((ns, ne))
    });

    FormatEdit {
        text: lines.join("\n"),
        cursor: new_cursor,
        selection: new_selection,
    }
}

const fn target_row_range(
    cursor: TextPos,
    selection: Option<(TextPos, TextPos)>,
) -> (usize, usize) {
    match selection {
        Some((start, end)) => {
            let last = if end.1 == 0 && end.0 > start.0 {
                end.0 - 1
            } else {
                end.0
            };
            (start.0, last)
        }
        None => (cursor.0, cursor.0),
    }
}

fn remove_prefixes(
    lines: &mut [String],
    rows: std::ops::RangeInclusive<usize>,
    kind: LinePrefixKind,
    deltas: &mut [ColDelta],
) {
    for row in rows {
        if let Some(plen) = line_prefix_len(&lines[row], kind) {
            lines[row].drain(..plen);
            deltas[row] = ColDelta::Remove(plen);
        }
    }
}

fn add_prefixes(
    lines: &mut [String],
    first_row: usize,
    last_row: usize,
    kind: LinePrefixKind,
    deltas: &mut [ColDelta],
) {
    let start_num =
        if matches!(kind, LinePrefixKind::Ordered) && first_row == last_row && first_row > 0 {
            ordered_list_number(&lines[first_row - 1]).map_or(1, |prev| prev.saturating_add(1))
        } else {
            1
        };
    for (idx, row) in (first_row..=last_row).enumerate() {
        let prefix = match kind {
            LinePrefixKind::Ordered => {
                let num = start_num.saturating_add(u64::try_from(idx).unwrap_or(u64::MAX));
                format!("{num}. ")
            }
            LinePrefixKind::Unordered => "- ".to_owned(),
            LinePrefixKind::Blockquote => "> ".to_owned(),
        };
        let plen = prefix.len();
        lines[row].insert_str(0, &prefix);
        deltas[row] = ColDelta::Add(plen);
    }
}

fn adjust_pos((row, col): TextPos, deltas: &[ColDelta], lines: &[String]) -> TextPos {
    let adjusted_col = match deltas[row] {
        ColDelta::Add(n) => col.saturating_add(n),
        ColDelta::Remove(n) => col.saturating_sub(n),
    };
    (row, adjusted_col.min(lines[row].chars().count()))
}
