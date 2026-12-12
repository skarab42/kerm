//! Deterministic camera discovery, label disambiguation, and candidate fallback ordering.

use std::{
    cmp::Ordering,
    collections::HashMap,
    sync::atomic::{AtomicBool, Ordering as AtomicOrdering},
};

use nokhwa::utils::{CameraIndex, CameraInfo};
use tracing::debug;

/// One discovered camera paired with its user-facing (disambiguated when needed) label.
#[derive(Clone, Debug)]
pub(super) struct CameraCandidate {
    pub(super) display_name: String,
    pub(super) info: CameraInfo,
}

/// Sorts discovered cameras deterministically and disambiguates duplicate `human_name()` values.
pub(super) fn format_camera_entries(mut infos: Vec<CameraInfo>) -> Vec<CameraCandidate> {
    infos.sort_by(|lhs, rhs| {
        cmp_camera_index(lhs.index(), rhs.index())
            .then_with(|| lhs.description().cmp(rhs.description()))
            .then_with(|| lhs.misc().cmp(&rhs.misc()))
            .then_with(|| lhs.human_name().cmp(&rhs.human_name()))
    });

    let mut name_counts: HashMap<String, usize> = HashMap::new();
    for info in &infos {
        *name_counts.entry(info.human_name()).or_insert(0) += 1;
    }

    infos
        .into_iter()
        .map(|info| {
            let raw_name = info.human_name();
            let is_duplicate = name_counts.get(&raw_name).copied().unwrap_or(0) > 1;
            let display_name = if is_duplicate {
                format_disambiguated_name(&raw_name, &info)
            } else {
                raw_name
            };
            CameraCandidate { display_name, info }
        })
        .collect()
}

/// Orders candidates so exact display-name matches come first, then raw `human_name()` matches,
/// followed by all remaining devices as fallback.
pub(super) fn order_camera_candidates(
    candidates: Vec<CameraCandidate>,
    preferred: Option<&str>,
) -> Vec<CameraCandidate> {
    let Some(pref) = preferred else {
        return candidates;
    };

    let mut exact = Vec::new();
    let mut raw_matches = Vec::new();
    let mut fallback = Vec::new();

    for candidate in candidates {
        if candidate.display_name == pref {
            exact.push(candidate);
        } else if candidate.info.human_name() == pref {
            raw_matches.push(candidate);
        } else {
            fallback.push(candidate);
        }
    }

    exact.extend(raw_matches);
    exact.extend(fallback);
    exact
}

/// Tries each candidate in order and returns the first `(display_name, opened_camera)` that works,
/// stopping early if `stop` is signaled.
pub(super) fn open_first_working_camera<T, F>(
    candidates: &[CameraCandidate],
    stop: &AtomicBool,
    mut opener: F,
) -> Result<(String, T), String>
where
    F: FnMut(&CameraIndex) -> Result<T, String>,
{
    let mut last_reason = "no camera device detected".to_owned();
    for candidate in candidates {
        if stop.load(AtomicOrdering::Relaxed) {
            return Err("camera open cancelled".to_owned());
        }
        match opener(candidate.info.index()) {
            Ok(cam) => return Ok((candidate.display_name.clone(), cam)),
            Err(reason) => {
                debug!(
                    camera = %candidate.display_name,
                    index = ?candidate.info.index(),
                    error = %reason,
                    "skipping camera candidate that failed to open"
                );
                last_reason = reason;
            }
        }
    }
    Err(last_reason)
}

fn cmp_camera_index(lhs: &CameraIndex, rhs: &CameraIndex) -> Ordering {
    match (lhs, rhs) {
        (CameraIndex::Index(a), CameraIndex::Index(b)) => a.cmp(b),
        (CameraIndex::Index(_), CameraIndex::String(_)) => Ordering::Less,
        (CameraIndex::String(_), CameraIndex::Index(_)) => Ordering::Greater,
        (CameraIndex::String(a), CameraIndex::String(b)) => a.cmp(b),
    }
}

fn format_disambiguated_name(raw_name: &str, info: &CameraInfo) -> String {
    if let Some(dev_path) = info
        .description()
        .strip_prefix("Video4Linux Device @ ")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return format!("{raw_name} ({dev_path})");
    }
    match info.index() {
        CameraIndex::Index(idx) => format!("{raw_name} (#{idx})"),
        CameraIndex::String(id) => format!("{raw_name} ({id})"),
    }
}
