//! Local filesystem and `clipboard` argument autocomplete for `/attach` and `/upload`.

use std::path::{Path, PathBuf};

use crate::command::SlashCompletion;

/// Maximum number of filesystem directory entries inspected per keystroke.
const MAX_DIR_SCAN: usize = 200;

/// Maximum number of completion suggestions returned for `/attach`.
const MAX_SUGGESTIONS: usize = 8;

/// Expands a leading `~` (or `~/` / `~\`) to the user's home directory when available.
#[must_use]
pub(crate) fn expand_tilde_path(raw: &str) -> PathBuf {
    if let Some(rest) = raw
        .strip_prefix("~/")
        .or_else(|| raw.strip_prefix(r"~\"))
        .or_else(|| (raw == "~").then_some(""))
        && let Some(home) = directories::UserDirs::new().map(|u| u.home_dir().to_path_buf())
    {
        return if rest.is_empty() {
            home
        } else {
            home.join(rest)
        };
    }
    PathBuf::from(raw)
}

/// Computes inline completions for `/attach <arg>` (suggesting `clipboard` and local paths).
#[must_use]
pub(crate) fn complete_attach_candidates(cmd: &str, arg: &str) -> Vec<SlashCompletion> {
    let mut results = Vec::new();
    let trimmed = arg.trim_start();
    let has_quote = trimmed.starts_with('"');
    let clean = trimmed.trim_start_matches('"');

    if !has_quote
        && !clean.contains(['/', '\\', ':'])
        && !clean.starts_with(['.', '~'])
        && (clean.is_empty() || "clipboard".starts_with(&clean.to_ascii_lowercase()))
    {
        results.push(SlashCompletion {
            label: "clipboard".to_owned(),
            insert: format!("{cmd} clipboard"),
        });
    }

    let remaining = MAX_SUGGESTIONS.saturating_sub(results.len());
    if remaining > 0 {
        results.extend(complete_fs_paths(cmd, clean, has_quote, remaining));
    }
    results
}

fn complete_fs_paths(
    cmd: &str,
    clean: &str,
    has_quote: bool,
    limit: usize,
) -> Vec<SlashCompletion> {
    let (dir_prefix, name_prefix, sep) = split_dir_and_name(clean);
    let read_target = resolve_read_dir(dir_prefix);
    let Ok(entries) = std::fs::read_dir(&read_target) else {
        return Vec::new();
    };

    let needle = name_prefix.to_lowercase();
    let show_hidden = name_prefix.starts_with('.');
    let mut matched: Vec<(u8, bool, String)> = entries
        .take(MAX_DIR_SCAN)
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().to_str()?.to_owned();
            if !show_hidden && name.starts_with('.') {
                return None;
            }
            let lower = name.to_lowercase();
            let rank = if needle.is_empty() || lower.starts_with(&needle) {
                0
            } else if lower.contains(&needle) {
                1
            } else {
                return None;
            };
            let is_dir = entry.file_type().is_ok_and(|ft| ft.is_dir());
            Some((rank, !is_dir, name))
        })
        .collect();

    matched.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    matched.truncate(limit);

    let fmt = PathFormat {
        cmd,
        dir_prefix,
        sep,
        has_quote,
    };
    matched
        .into_iter()
        .map(|(_, not_dir, name)| fmt.completion(&name, !not_dir))
        .collect()
}

fn split_dir_and_name(clean: &str) -> (&str, &str, char) {
    let default_sep = std::path::MAIN_SEPARATOR;
    clean.rfind(['/', '\\']).map_or_else(
        || {
            if clean == "~" {
                ("~", "", default_sep)
            } else {
                ("", clean, default_sep)
            }
        },
        |idx| {
            let sep = clean.as_bytes()[idx] as char;
            (&clean[..=idx], &clean[idx + 1..], sep)
        },
    )
}

fn resolve_read_dir(dir_prefix: &str) -> PathBuf {
    if dir_prefix.is_empty() {
        Path::new(".").to_path_buf()
    } else {
        expand_tilde_path(dir_prefix)
    }
}

struct PathFormat<'a> {
    cmd: &'a str,
    dir_prefix: &'a str,
    sep: char,
    has_quote: bool,
}

impl PathFormat<'_> {
    fn completion(&self, name: &str, is_dir: bool) -> SlashCompletion {
        let label = if is_dir {
            format!("{name}{}", self.sep)
        } else {
            name.to_owned()
        };
        let joined = if self.dir_prefix == "~" {
            format!("~{}{label}", self.sep)
        } else {
            format!("{}{label}", self.dir_prefix)
        };
        let formatted = if self.has_quote || joined.contains(' ') {
            if is_dir {
                format!("\"{joined}")
            } else {
                format!("\"{joined}\"")
            }
        } else {
            joined
        };
        SlashCompletion {
            label,
            insert: format!("{} {formatted}", self.cmd),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn complete_attach_suggests_clipboard_and_local_files() {
        let base = complete_attach_candidates("/attach", "");
        assert_eq!(base.first().map(|c| c.label.as_str()), Some("clipboard"));
        assert_eq!(
            base.first().map(|c| c.insert.as_str()),
            Some("/attach clipboard")
        );

        let dir =
            std::env::temp_dir().join(format!("kerm-chat-path-complete-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("demo-pic.png");
        assert!(std::fs::write(&file, b"png").is_ok());

        let prefix = format!("{}{}demo", dir.display(), std::path::MAIN_SEPARATOR);
        let matches = complete_attach_candidates("/attach", &prefix);
        assert!(matches.iter().any(|c| c.label == "demo-pic.png"));

        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_dir(&dir);
    }
}
