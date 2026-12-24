//! Recording plan, tape discovery, and binary path resolution for `cargo xtask studio`.

use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
};

use super::RecordTarget;

#[derive(Debug, Clone)]
pub(crate) struct StudioPaths {
    pub(crate) repo_root: PathBuf,
    pub(crate) tapes_dir: PathBuf,
    pub(crate) chat_tapes_dir: PathBuf,
    pub(crate) showcase_tapes_dir: PathBuf,
    pub(crate) portraits_dir: PathBuf,
    pub(crate) out_dir: PathBuf,
    pub(crate) captures_dir: PathBuf,
}

impl StudioPaths {
    pub(crate) fn from_repo_root(repo_root: &Path) -> Self {
        let studio_dir = repo_root.join("studio");
        let tapes_dir = studio_dir.join("tapes");
        Self {
            repo_root: repo_root.to_path_buf(),
            chat_tapes_dir: tapes_dir.join("chat"),
            showcase_tapes_dir: tapes_dir.join("showcase"),
            portraits_dir: studio_dir.join("assets").join("portraits"),
            out_dir: studio_dir.join("out"),
            captures_dir: studio_dir.join("remotion").join("public").join("captures"),
            tapes_dir,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum JobKind {
    ChatDocs,
    ChatShowcase,
    MeetSplit,
    MeetSingle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RecordingJob {
    pub(crate) kind: JobKind,
    pub(crate) files: Vec<PathBuf>,
}

const FLAG_NEEDS_CHAT: u8 = 1 << 0;
const FLAG_NEEDS_MEET: u8 = 1 << 1;
const FLAG_HAS_DOCS: u8 = 1 << 2;
const FLAG_HAS_SHOWCASE: u8 = 1 << 3;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct PlanRequirements(u8);

impl PlanRequirements {
    pub(crate) const fn needs_chat(self) -> bool {
        (self.0 & FLAG_NEEDS_CHAT) != 0
    }

    pub(crate) const fn needs_meet(self) -> bool {
        (self.0 & FLAG_NEEDS_MEET) != 0
    }

    pub(crate) const fn has_docs_tapes(self) -> bool {
        (self.0 & FLAG_HAS_DOCS) != 0
    }

    pub(crate) const fn has_showcase_tapes(self) -> bool {
        (self.0 & FLAG_HAS_SHOWCASE) != 0
    }
}

pub(crate) fn summarize_plan(jobs: &[RecordingJob]) -> PlanRequirements {
    let mut mask = 0_u8;

    for job in jobs {
        match job.kind {
            JobKind::ChatDocs => {
                mask |= FLAG_NEEDS_CHAT | FLAG_HAS_DOCS;
            }
            JobKind::ChatShowcase => {
                mask |= FLAG_NEEDS_CHAT | FLAG_NEEDS_MEET | FLAG_HAS_SHOWCASE;
            }
            JobKind::MeetSplit | JobKind::MeetSingle => {
                mask |= FLAG_NEEDS_MEET | FLAG_HAS_SHOWCASE;
            }
        }
    }

    PlanRequirements(mask)
}

fn list_tapes_sorted(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = fs::read_dir(dir)
        .map_err(|err| format!("failed to read tape directory `{}`: {err}", dir.display()))?;
    let mut tapes = Vec::new();
    for entry in entries {
        let entry =
            entry.map_err(|err| format!("failed to read entry in `{}`: {err}", dir.display()))?;
        let path = entry.path();
        if path.is_file() && path.extension() == Some(OsStr::new("tape")) {
            tapes.push(path);
        }
    }
    tapes.sort_by(|left, right| {
        let left_key = (left.file_stem(), left.file_name());
        let right_key = (right.file_stem(), right.file_name());
        left_key.cmp(&right_key)
    });
    Ok(tapes)
}

pub(crate) fn collect_validation_tapes(paths: &StudioPaths) -> Result<Vec<PathBuf>, String> {
    let mut all = Vec::new();
    for dir in [
        &paths.tapes_dir,
        &paths.chat_tapes_dir,
        &paths.showcase_tapes_dir,
    ] {
        all.extend(list_tapes_sorted(dir)?);
    }
    if all.is_empty() {
        return Err(format!(
            "no `.tape` files found under `{}`",
            paths.tapes_dir.display()
        ));
    }
    Ok(all)
}

fn is_numbered_tape(path: &Path) -> bool {
    path.file_name()
        .and_then(OsStr::to_str)
        .is_some_and(|name| name.as_bytes().first().is_some_and(u8::is_ascii_digit))
}

fn resolve_target_plan(
    paths: &StudioPaths,
    target: RecordTarget,
) -> Result<Vec<RecordingJob>, String> {
    let mut plan = Vec::new();

    if matches!(target, RecordTarget::Docs | RecordTarget::All) {
        for tape in list_tapes_sorted(&paths.chat_tapes_dir)? {
            if is_numbered_tape(&tape) {
                plan.push(RecordingJob {
                    kind: JobKind::ChatDocs,
                    files: vec![tape],
                });
            }
        }
    }

    if matches!(target, RecordTarget::Showcase | RecordTarget::All) {
        let chat_showcase = paths.showcase_tapes_dir.join("chat.tape");
        if chat_showcase.is_file() {
            plan.push(RecordingJob {
                kind: JobKind::ChatShowcase,
                files: vec![chat_showcase],
            });
        }
        let alex = paths.showcase_tapes_dir.join("meet-alex.tape");
        let alice = paths.showcase_tapes_dir.join("meet-alice.tape");
        if alex.is_file() && alice.is_file() {
            plan.push(RecordingJob {
                kind: JobKind::MeetSplit,
                files: vec![alex, alice],
            });
        }
    }

    if plan.is_empty() {
        return Err(format!("no tapes matched target `{target:?}`"));
    }

    Ok(plan)
}

pub(crate) fn same_directory(left: &Path, right: &Path) -> bool {
    let left = if left.as_os_str().is_empty() {
        Path::new(".")
    } else {
        left
    };
    let right = if right.as_os_str().is_empty() {
        Path::new(".")
    } else {
        right
    };
    if left == right {
        return true;
    }
    match (fs::canonicalize(left), fs::canonicalize(right)) {
        (Ok(canon_left), Ok(canon_right)) => canon_left == canon_right,
        _ => false,
    }
}

pub(crate) fn classify_single_tape(paths: &StudioPaths, tape: &Path) -> JobKind {
    let in_showcase = tape
        .parent()
        .is_some_and(|parent| same_directory(parent, &paths.showcase_tapes_dir));
    if in_showcase {
        if tape.file_name() == Some(OsStr::new("chat.tape")) {
            JobKind::ChatShowcase
        } else {
            JobKind::MeetSingle
        }
    } else {
        JobKind::ChatDocs
    }
}

fn resolve_filtered_plan(paths: &StudioPaths, filter: &str) -> Result<Vec<RecordingJob>, String> {
    let alex = paths.showcase_tapes_dir.join("meet-alex.tape");
    let alice = paths.showcase_tapes_dir.join("meet-alice.tape");
    if matches!(filter, "meet" | "meet-split") && alex.is_file() && alice.is_file() {
        return Ok(vec![RecordingJob {
            kind: JobKind::MeetSplit,
            files: vec![alex, alice],
        }]);
    }

    let with_ext = format!("{filter}.tape");
    let candidates = [
        PathBuf::from(filter),
        paths.repo_root.join(filter),
        paths.chat_tapes_dir.join(filter),
        paths.chat_tapes_dir.join(&with_ext),
        paths.showcase_tapes_dir.join(filter),
        paths.showcase_tapes_dir.join(&with_ext),
    ];

    for candidate in candidates {
        if candidate.is_file() {
            let resolved = fs::canonicalize(&candidate).map_err(|err| {
                format!(
                    "failed to canonicalize tape `{}`: {err}",
                    candidate.display()
                )
            })?;
            let kind = classify_single_tape(paths, &resolved);
            return Ok(vec![RecordingJob {
                kind,
                files: vec![resolved],
            }]);
        }
    }

    Err(format!(
        "tape `{filter}` not found in `{}` or `{}`",
        paths.chat_tapes_dir.display(),
        paths.showcase_tapes_dir.display()
    ))
}

pub(crate) fn resolve_plan(
    paths: &StudioPaths,
    target: RecordTarget,
    filter: Option<&str>,
) -> Result<Vec<RecordingJob>, String> {
    filter
        .map(str::trim)
        .filter(|val| !val.is_empty())
        .map_or_else(
            || resolve_target_plan(paths, target),
            |name| resolve_filtered_plan(paths, name),
        )
}

pub(crate) fn relative_tape_arg(repo_root: &Path, tape_path: &Path) -> Result<String, String> {
    if let Ok(rel) = tape_path.strip_prefix(repo_root) {
        return Ok(rel.to_string_lossy().into_owned());
    }

    let canon_root = fs::canonicalize(repo_root).map_err(|err| {
        format!(
            "failed to canonicalize repo root `{}`: {err}",
            repo_root.display()
        )
    })?;
    let canon_tape = fs::canonicalize(tape_path).map_err(|err| {
        format!(
            "failed to canonicalize tape path `{}`: {err}",
            tape_path.display()
        )
    })?;
    let Ok(rel) = canon_tape.strip_prefix(&canon_root) else {
        return Err(format!(
            "tape `{}` is outside repository root `{}`",
            tape_path.display(),
            repo_root.display()
        ));
    };
    Ok(rel.to_string_lossy().into_owned())
}
