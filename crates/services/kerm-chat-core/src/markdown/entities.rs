//! Neutralization of hazardous `CommonMark` numeric and named HTML character references.

use kerm_app::{
    markdown_scan::{CodeBlockTracker, LineCodeKind, find_inline_code_ranges, is_escaped_at},
    text::is_bidi_override,
};
use pulldown_cmark::{Event, Parser};

use super::transform_outside_ranges;

/// Maximum byte length of a `CommonMark` character reference (`&CounterClockwiseContourIntegral;`).
const MAX_ENTITY_BYTES: usize = 34;

/// Returns `true` for decoded characters that must never appear in plain-text output
/// (C0/C1 controls, Unicode `BiDi` overrides/isolates, and non-ZWJ zero-width/BOM hazards).
///
/// Preserves `U+200D` (ZWJ) so compound emoji sequences (`👨‍👩‍👧‍👦`, `👩‍💻`) stay intact.
pub(super) const fn is_plain_text_hazard(ch: char) -> bool {
    ch.is_control()
        || is_bidi_override(ch)
        || matches!(ch, '\u{200b}'..='\u{200c}' | '\u{2060}' | '\u{feff}')
}

/// Returns `true` for characters that are hazardous when introduced via `CommonMark` character
/// references (all [`is_plain_text_hazard`] characters plus `U+200D` ZWJ).
pub(super) const fn is_hazardous_entity_char(ch: char) -> bool {
    is_plain_text_hazard(ch) || ch == '\u{200d}'
}

/// Strips unescaped `CommonMark` numeric (`&#27;`, `&#x202e;`) and named (`&lrm;`, `&ZeroWidthSpace;`,
/// `&Tab;`, `&NewLine;`) character references that decode to hazardous characters, outside code
/// block bodies and inline code spans.
///
/// Opening fence info strings are also scanned because `CommonMark` decodes character references
/// in fenced code block info strings.
pub(super) fn neutralize_hazardous_char_refs(input: &str) -> String {
    if !input.contains('&') {
        return input.to_owned();
    }

    let mut out = String::with_capacity(input.len());
    let mut tracker = CodeBlockTracker::default();

    for (idx, line) in input.split('\n').enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let was_fenced = tracker.is_in_fenced_code();
        let kind = tracker.step_line(line);
        if kind == LineCodeKind::Normal {
            let code_ranges = find_inline_code_ranges(line);
            transform_outside_ranges(line, &code_ranges, &mut out, neutralize_slice);
        } else if kind == LineCodeKind::FencedCode && !was_fenced {
            neutralize_slice(line, 0, line.len(), &mut out);
        } else {
            out.push_str(line);
        }
    }
    out
}

fn neutralize_slice(line: &str, start: usize, end: usize, out: &mut String) {
    let base = out.len();
    if !neutralize_pass(&line[start..end], out) {
        return;
    }
    let mut current = out.split_off(base);
    let mut next = String::with_capacity(current.len());
    while neutralize_pass(&current, &mut next) {
        std::mem::swap(&mut current, &mut next);
        next.clear();
    }
    out.push_str(&next);
}

fn neutralize_pass(slice: &str, out: &mut String) -> bool {
    let bytes = slice.as_bytes();
    let mut idx = 0_usize;
    let mut removed = false;
    while idx < bytes.len() {
        if bytes[idx] == b'&'
            && !is_escaped_at(bytes, idx)
            && let Some(ref_len) = hazardous_char_ref_len(&slice[idx..])
        {
            idx += ref_len;
            removed = true;
            continue;
        }
        let Some(ch) = slice[idx..].chars().next() else {
            break;
        };
        out.push(ch);
        idx += ch.len_utf8();
    }
    removed
}

fn hazardous_char_ref_len(candidate: &str) -> Option<usize> {
    let semi = candidate
        .as_bytes()
        .iter()
        .take(MAX_ENTITY_BYTES)
        .position(|&b| b == b';')?;
    if semi < 3 {
        return None;
    }
    let body = &candidate[1..semi];
    let total_len = semi + 1;

    if let Some(num) = body.strip_prefix('#') {
        return parse_numeric_char_ref(num)
            .filter(|&ch| is_hazardous_entity_char(ch))
            .map(|_| total_len);
    }

    let valid_name = body.bytes().next().is_some_and(|b| b.is_ascii_alphabetic())
        && body.bytes().all(|b| b.is_ascii_alphanumeric());
    (valid_name && is_hazardous_named_entity(&candidate[..total_len])).then_some(total_len)
}

fn parse_numeric_char_ref(num: &str) -> Option<char> {
    let code = if let Some(hex) = num.strip_prefix(['x', 'X']) {
        if !(1..=6).contains(&hex.len()) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let Ok(val) = u32::from_str_radix(hex, 16) else {
            return None;
        };
        val
    } else {
        if !(1..=7).contains(&num.len()) || !num.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let Ok(val) = num.parse::<u32>() else {
            return None;
        };
        val
    };
    char::from_u32(code)
}

fn is_hazardous_named_entity(entity: &str) -> bool {
    let probe = format!("x{entity}x");
    Parser::new(&probe).any(|event| match event {
        Event::Text(text) => text.chars().any(is_hazardous_entity_char),
        _ => false,
    })
}
