//! Unicode-safe case-insensitive search term highlight range calculation.

use std::ops::Range;

/// Finds merged, non-overlapping UTF-8 byte ranges in `text` matching any non-empty term in
/// `terms` (case-insensitive).
///
/// Overlapping or adjacent matches across terms are merged into a single range. Handles Unicode
/// case-folding length changes (such as `İ` or `K`) without ever returning a range that splits a
/// UTF-8 character boundary.
///
/// Returns an empty `Vec` when `text` is empty, `terms` contains no non-empty terms, or no match
/// is found.
#[must_use]
pub fn find_highlight_ranges(text: &str, terms: &[String]) -> Vec<Range<usize>> {
    if text.is_empty() || terms.is_empty() {
        return Vec::new();
    }

    let needles: Vec<String> = terms
        .iter()
        .filter(|term| !term.is_empty())
        .map(|term| term.to_lowercase())
        .filter(|needle| !needle.is_empty())
        .collect();
    if needles.is_empty() {
        return Vec::new();
    }

    let (lower_text, byte_to_orig) = build_folded_index(text);
    let mut ranges = Vec::new();
    for needle in &needles {
        collect_matches(&lower_text, &byte_to_orig, needle, &mut ranges);
    }

    if ranges.is_empty() {
        return Vec::new();
    }

    merge_ranges(ranges)
}

fn build_folded_index(text: &str) -> (String, Vec<(usize, usize)>) {
    let mut lower_text = String::with_capacity(text.len());
    let mut byte_to_orig = Vec::with_capacity(text.len());

    for (orig_start, ch) in text.char_indices() {
        let orig_end = orig_start + ch.len_utf8();
        for lower_ch in ch.to_lowercase() {
            let before = lower_text.len();
            lower_text.push(lower_ch);
            let added = lower_text.len() - before;
            for _ in 0..added {
                byte_to_orig.push((orig_start, orig_end));
            }
        }
    }

    (lower_text, byte_to_orig)
}

fn collect_matches(
    lower_text: &str,
    byte_to_orig: &[(usize, usize)],
    needle: &str,
    out: &mut Vec<(usize, usize)>,
) {
    let mut search_from = 0;
    while let Some(haystack) = lower_text.get(search_from..) {
        let Some(rel) = haystack.find(needle) else {
            break;
        };
        let match_start = search_from + rel;
        let match_end = match_start + needle.len();
        if let (Some(&(orig_start, _)), Some(&(_, orig_end))) = (
            byte_to_orig.get(match_start),
            byte_to_orig.get(match_end.saturating_sub(1)),
        ) && orig_start < orig_end
        {
            out.push((orig_start, orig_end));
        }

        let step = lower_text
            .get(match_start..)
            .and_then(|rest| rest.chars().next())
            .map_or(1, char::len_utf8);
        search_from = match_start + step;
    }
}

fn merge_ranges(mut ranges: Vec<(usize, usize)>) -> Vec<Range<usize>> {
    ranges.sort_unstable();
    let mut merged: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
    for (start, end) in ranges {
        if let Some(last) = merged.last_mut()
            && start <= last.end
        {
            last.end = last.end.max(end);
        } else {
            merged.push(start..end);
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::find_highlight_ranges;

    fn terms(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    fn slices<'a>(text: &'a str, ranges: &[std::ops::Range<usize>]) -> Vec<&'a str> {
        ranges.iter().filter_map(|r| text.get(r.clone())).collect()
    }

    #[test]
    fn empty_terms_and_no_match_return_empty_ranges() {
        let empty: Vec<std::ops::Range<usize>> = Vec::new();
        assert_eq!(find_highlight_ranges("deploy prod", &[]), empty);
        assert_eq!(find_highlight_ranges("deploy prod", &terms(&[""])), empty);
        assert_eq!(
            find_highlight_ranges("deploy prod", &terms(&["rollback"])),
            empty
        );
        assert_eq!(find_highlight_ranges("", &terms(&["deploy"])), empty);
    }

    #[test]
    fn ascii_case_insensitive_and_multiple_occurrences() {
        let text = "Deploy now, DEPLOY later!";
        let ranges = find_highlight_ranges(text, &terms(&["deploy"]));
        assert_eq!(ranges, vec![0..6, 12..18]);
        assert_eq!(slices(text, &ranges), vec!["Deploy", "DEPLOY"]);
    }

    #[test]
    fn merges_overlapping_and_adjacent_terms() {
        let text = "foobar baz";
        let ranges = find_highlight_ranges(text, &terms(&["foo", "bar", "ooba"]));
        assert_eq!(ranges, vec![0..6]);
        assert_eq!(slices(text, &ranges), vec!["foobar"]);

        let repeated = find_highlight_ranges("aaaa", &terms(&["aa"]));
        assert_eq!(repeated, vec![0..4]);
    }

    #[test]
    fn handles_accented_multibyte_and_emoji_text_safely() {
        let text = "🚀 Déploiement réussi à Genève!";
        let ranges = find_highlight_ranges(text, &terms(&["déploiement", "genève"]));
        assert_eq!(slices(text, &ranges), vec!["Déploiement", "Genève"]);
    }

    #[test]
    fn handles_unicode_case_fold_length_changes_without_panicking() {
        // 'İ' (U+0130, 2 bytes) lowercases to "i\u{0307}" (3 bytes)
        let turkish = "İstanbul deploy İZMİR";
        let ranges = find_highlight_ranges(turkish, &terms(&["i", "deploy"]));
        assert_eq!(slices(turkish, &ranges), vec!["İ", "deploy", "İ", "İ"]);

        // 'ß' (U+00DF, 2 bytes) and Kelvin sign U+212A (3 bytes -> 'k', 1 byte)
        let kelvin = format!("{}elvin", '\u{212a}');
        let german = format!("Straße {kelvin}");
        let ranges_de = find_highlight_ranges(&german, &terms(&["ß", "kelvin"]));
        assert_eq!(slices(&german, &ranges_de), vec!["ß", kelvin.as_str()]);
    }
}
