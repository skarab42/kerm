//! Local filesystem and `clipboard` argument autocomplete for `/attach` and `/upload`.

use std::{
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

use kerm_app::SlashCompletion;

/// Maximum number of filesystem directory entries inspected per keystroke.
const MAX_DIR_SCAN: usize = 200;

/// Maximum number of completion suggestions returned for `/attach`.
const MAX_SUGGESTIONS: usize = 8;

/// TTL for cached directory listings to avoid re-running `read_dir` on every TUI redraw frame.
const DIR_CACHE_TTL: Duration = Duration::from_secs(2);

struct CachedDirListing {
    dir: PathBuf,
    fetched_at: Instant,
    entries: Vec<(String, bool)>,
}

fn dir_listing_cache() -> &'static Mutex<Option<CachedDirListing>> {
    static CACHE: OnceLock<Mutex<Option<CachedDirListing>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

fn read_dir_entries(read_target: &Path) -> Vec<(String, bool)> {
    let Ok(entries) = std::fs::read_dir(read_target) else {
        return Vec::new();
    };
    entries
        .take(MAX_DIR_SCAN)
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().to_str()?.to_owned();
            let is_dir = entry.file_type().is_ok_and(|ft| ft.is_dir());
            Some((name, is_dir))
        })
        .collect()
}

fn read_dir_entries_cached(read_target: &Path) -> Vec<(String, bool)> {
    if let Ok(guard) = dir_listing_cache().lock()
        && let Some(cached) = guard.as_ref()
        && cached.dir == read_target
        && cached.fetched_at.elapsed() < DIR_CACHE_TTL
    {
        return cached.entries.clone();
    }

    let listed = read_dir_entries(read_target);
    if let Ok(mut guard) = dir_listing_cache().lock() {
        *guard = Some(CachedDirListing {
            dir: read_target.to_path_buf(),
            fetched_at: Instant::now(),
            entries: listed.clone(),
        });
    }
    listed
}

/// Expands a leading `~` (or `~/` / `~\`) to the user's home directory when available.
#[must_use]
pub fn expand_tilde_path(raw: &str) -> PathBuf {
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
pub fn complete_attach_candidates(cmd: &str, arg: &str) -> Vec<SlashCompletion> {
    complete_attach_candidates_in_dir(cmd, arg, Path::new("."), true)
}

fn complete_attach_candidates_in_dir(
    cmd: &str,
    arg: &str,
    base_dir: &Path,
    use_cache: bool,
) -> Vec<SlashCompletion> {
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
        let query = FsCompleteQuery {
            cmd,
            clean,
            has_quote,
            limit: remaining,
            base_dir,
            use_cache,
        };
        results.extend(complete_fs_paths(&query));
    }
    results
}

struct FsCompleteQuery<'a> {
    cmd: &'a str,
    clean: &'a str,
    has_quote: bool,
    limit: usize,
    base_dir: &'a Path,
    use_cache: bool,
}

fn complete_fs_paths(query: &FsCompleteQuery<'_>) -> Vec<SlashCompletion> {
    let (dir_prefix, name_prefix, sep) = split_dir_and_name(query.clean);
    let read_target = resolve_read_dir(dir_prefix, query.base_dir);
    let entries = if query.use_cache {
        read_dir_entries_cached(&read_target)
    } else {
        read_dir_entries(&read_target)
    };

    let needle = name_prefix.to_lowercase();
    let show_hidden = name_prefix.starts_with('.');
    let mut matched: Vec<(u8, bool, String)> = entries
        .into_iter()
        .filter_map(|(name, is_dir)| {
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
            Some((rank, !is_dir, name))
        })
        .collect();

    matched.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    matched.truncate(query.limit);

    let fmt = PathFormat {
        cmd: query.cmd,
        dir_prefix,
        sep,
        has_quote: query.has_quote,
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

fn resolve_read_dir(dir_prefix: &str, base_dir: &Path) -> PathBuf {
    if dir_prefix.is_empty() {
        base_dir.to_path_buf()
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
    fn complete_attach_suggests_clipboard_and_local_files() -> std::io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let file = dir.join("demo-pic.png");
        std::fs::write(&file, b"png")?;

        let base = complete_attach_candidates_in_dir("/attach", "", dir, false);
        assert_eq!(base.first().map(|c| c.label.as_str()), Some("clipboard"));
        assert_eq!(
            base.first().map(|c| c.insert.as_str()),
            Some("/attach clipboard")
        );
        assert!(base.iter().any(|c| c.label == "demo-pic.png"));

        let prefix = format!("{}{}demo", dir.display(), std::path::MAIN_SEPARATOR);
        let matches = complete_attach_candidates_in_dir("/attach", &prefix, dir, false);
        assert!(matches.iter().any(|c| c.label == "demo-pic.png"));

        Ok(())
    }
}
