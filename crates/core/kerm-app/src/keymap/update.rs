//! Non-destructive updater for existing custom keymap `.toml` files (`/keymap update`).

use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::Path,
};

use super::{
    KeymapFile, KeymapPreset,
    file::normalize_custom_keymap_name,
    lifecycle::KeymapFileOutcome,
    scaffold::{
        KeymapScaffoldSection, common_scaffold_sections, format_scaffold_entry_line,
        render_section_into,
    },
};
use crate::custom_file::{resolve_existing_toml_file, validated_custom_name};

struct SectionSpan {
    end_line: usize,
    present_keys: BTreeSet<String>,
}

/// Non-destructively appends newly added sections and commented action entries to `<dir>/<name>.toml`.
///
/// - Never modifies or deletes existing lines, comments, or active overrides.
/// - Refuses to modify files with invalid TOML, returning [`KeymapFileOutcome::InvalidToml`].
/// - Validates the resulting TOML before writing back to disk.
#[must_use]
pub fn update_keymap_file(
    dir: &Path,
    raw_name: &str,
    app_sections_for_base: impl FnOnce(KeymapPreset) -> Vec<KeymapScaffoldSection>,
) -> KeymapFileOutcome {
    let name = match validated_custom_name(raw_name, "keymap", normalize_custom_keymap_name) {
        Ok(name) => name,
        Err(err) => return KeymapFileOutcome::Failed(err.to_string()),
    };
    let path = match resolve_existing_toml_file(dir, &name, "keymap") {
        Ok(path) => path,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return KeymapFileOutcome::NotFound(name);
        }
        Err(err) => return KeymapFileOutcome::Failed(err.to_string()),
    };
    let raw = match fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(err) => return KeymapFileOutcome::Failed(err.to_string()),
    };
    let parsed_table = match toml::from_str::<toml::Table>(&raw) {
        Ok(table) => table,
        Err(err) => {
            return KeymapFileOutcome::InvalidToml {
                name,
                detail: err.to_string(),
            };
        }
    };

    let base = KeymapFile::from_table(parsed_table.clone()).base();
    let mut expected = common_scaffold_sections(base);
    expected.extend(app_sections_for_base(base));

    apply_non_destructive_update(&name, &path, &raw, &parsed_table, &expected)
}

#[derive(Default)]
struct UpdateCollector {
    insertions: BTreeMap<usize, Vec<String>>,
    appended_sections: Vec<String>,
    added_actions: Vec<String>,
    added_sections: Vec<String>,
}

fn apply_non_destructive_update(
    name: &str,
    path: &Path,
    raw: &str,
    parsed_table: &toml::Table,
    expected: &[KeymapScaffoldSection],
) -> KeymapFileOutcome {
    let eol = if raw.contains("\r\n") { "\r\n" } else { "\n" };
    let lines: Vec<&str> = raw.lines().collect();
    let sections = scan_existing_sections(&lines);
    let mut acc = UpdateCollector::default();

    for sec in expected {
        let header_key = format!("{}.{}", sec.app, sec.section);
        if let Some(span) = sections.get(&header_key) {
            collect_missing_actions(sec, span, (&lines, parsed_table), &mut acc);
        } else if !table_has_section(parsed_table, sec.app, sec.section) {
            let mut rendered = String::new();
            render_section_into(&mut rendered, sec, None);
            acc.appended_sections.push(rendered);
            acc.added_sections.push(format!("[{header_key}]"));
            for entry in &sec.entries {
                acc.added_actions
                    .push(format!("{header_key}.{}", entry.action));
            }
        }
    }

    if acc.added_actions.is_empty() && acc.added_sections.is_empty() {
        return KeymapFileOutcome::AlreadyUpToDate(name.to_owned());
    }

    let updated = assemble_updated_content(&lines, &acc.insertions, &acc.appended_sections, eol);
    if let Err(err) = toml::from_str::<toml::Table>(&updated) {
        return KeymapFileOutcome::Failed(format!("generated invalid TOML: {err}"));
    }
    if let Err(err) = fs::write(path, &updated) {
        return KeymapFileOutcome::Failed(err.to_string());
    }
    KeymapFileOutcome::Updated {
        name: name.to_owned(),
        path: path.to_path_buf(),
        added_actions: acc.added_actions,
        added_sections: acc.added_sections,
    }
}

fn collect_missing_actions(
    sec: &KeymapScaffoldSection,
    span: &SectionSpan,
    (lines, parsed_table): (&[&str], &toml::Table),
    acc: &mut UpdateCollector,
) {
    let parsed_sec = parsed_table
        .get(sec.app)
        .and_then(toml::Value::as_table)
        .and_then(|t| t.get(sec.section))
        .and_then(toml::Value::as_table);

    let mut missing_lines = Vec::new();
    for entry in &sec.entries {
        let in_text = span.present_keys.contains(entry.action);
        let in_table = parsed_sec.is_some_and(|t| t.contains_key(entry.action));
        if !in_text && !in_table {
            let line =
                format_scaffold_entry_line(entry.action, &entry.keys, entry.description, false);
            missing_lines.push(line.trim_end_matches('\n').to_owned());
            acc.added_actions
                .push(format!("{}.{}.{}", sec.app, sec.section, entry.action));
        }
    }
    if !missing_lines.is_empty() {
        let insert_idx = last_non_blank_before(lines, span.end_line);
        acc.insertions
            .entry(insert_idx)
            .or_default()
            .extend(missing_lines);
    }
}

fn scan_existing_sections(lines: &[&str]) -> BTreeMap<String, SectionSpan> {
    let mut headers: Vec<(String, usize)> = Vec::new();
    for (idx, line) in lines.iter().enumerate() {
        if let Some(name) = parse_section_header(line) {
            headers.push((name, idx));
        }
    }

    let mut spans = BTreeMap::new();
    for (pos, (name, start)) in headers.iter().enumerate() {
        let end_line = headers.get(pos + 1).map_or(lines.len(), |(_, next)| *next);
        let mut present_keys = BTreeSet::new();
        for line in &lines[(*start + 1)..end_line] {
            if let Some(key) = parse_action_key_in_line(line) {
                present_keys.insert(key.to_owned());
            }
        }
        spans
            .entry(name.clone())
            .and_modify(|existing: &mut SectionSpan| {
                existing.end_line = end_line;
                existing.present_keys.extend(present_keys.iter().cloned());
            })
            .or_insert(SectionSpan {
                end_line,
                present_keys,
            });
    }
    spans
}

fn parse_section_header(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if !trimmed.starts_with('[') || trimmed.starts_with("[[") {
        return None;
    }
    let rest = trimmed.strip_prefix('[')?;
    let end = rest.find(']')?;
    let after = rest[end + 1..].trim();
    if !after.is_empty() && !after.starts_with('#') {
        return None;
    }
    let header = rest[..end].trim();
    let normalized: String = header
        .split('.')
        .map(str::trim)
        .collect::<Vec<_>>()
        .join(".");
    (!normalized.is_empty()).then_some(normalized)
}

fn parse_action_key_in_line(line: &str) -> Option<&str> {
    let trimmed = line.trim();
    let candidate = trimmed.strip_prefix('#').map_or(trimmed, str::trim_start);
    let (lhs, _) = candidate.split_once('=')?;
    let key = lhs.trim();
    let valid_ident = !key.is_empty()
        && key
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-');
    valid_ident.then_some(key)
}

fn last_non_blank_before(lines: &[&str], end_line: usize) -> usize {
    let mut idx = end_line;
    while idx > 0 && lines[idx - 1].trim().is_empty() {
        idx -= 1;
    }
    idx
}

fn table_has_section(table: &toml::Table, app: &str, section: &str) -> bool {
    table
        .get(app)
        .and_then(toml::Value::as_table)
        .and_then(|t| t.get(section))
        .is_some()
}

fn assemble_updated_content(
    lines: &[&str],
    insertions: &BTreeMap<usize, Vec<String>>,
    appended_sections: &[String],
    eol: &str,
) -> String {
    let mut out_lines: Vec<String> = Vec::with_capacity(lines.len() + insertions.len() * 2);
    for (idx, line) in lines.iter().enumerate() {
        if let Some(extra) = insertions.get(&idx) {
            out_lines.extend(extra.iter().cloned());
        }
        out_lines.push((*line).to_owned());
    }
    if let Some(extra) = insertions.get(&lines.len()) {
        out_lines.extend(extra.iter().cloned());
    }

    let mut result = out_lines.join(eol);
    if !result.is_empty() && !result.ends_with(eol) {
        result.push_str(eol);
    }
    for sec in appended_sections {
        if !result.is_empty() && !result.ends_with(&format!("{eol}{eol}")) {
            result.push_str(eol);
        }
        for sec_line in sec.lines() {
            result.push_str(sec_line);
            result.push_str(eol);
        }
    }
    result
}
