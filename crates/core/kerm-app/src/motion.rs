//! Reduced-motion accessibility mode detection (`NO_MOTION` / `REDUCED_MOTION`).

use std::ffi::OsString;

/// Returns `true` when either `NO_MOTION` or `REDUCED_MOTION` is set and non-empty
/// in the process environment.
#[must_use]
pub fn reduced_motion() -> bool {
    reduced_motion_with(|key| std::env::var_os(key))
}

fn reduced_motion_with(get_env: impl Fn(&str) -> Option<OsString>) -> bool {
    is_non_empty_os(&get_env, "NO_MOTION") || is_non_empty_os(&get_env, "REDUCED_MOTION")
}

fn is_non_empty_os(get_env: &impl Fn(&str) -> Option<OsString>, key: &str) -> bool {
    get_env(key).is_some_and(|val| !val.is_empty())
}

/// Resolves the effective reduced-motion flag from persisted configuration and environment.
#[must_use]
pub const fn resolve_reduced_motion(config: bool, env: bool) -> bool {
    config || env
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::{reduced_motion_with, resolve_reduced_motion};

    #[test]
    fn reduced_motion_with_checks_non_empty_env_vars() {
        assert!(!reduced_motion_with(|_| None));
        assert!(!reduced_motion_with(|_| Some(OsString::new())));
        assert!(!reduced_motion_with(|key| match key {
            "NO_MOTION" => Some(OsString::new()),
            _ => None,
        }));
        assert!(!reduced_motion_with(|key| match key {
            "REDUCED_MOTION" => Some(OsString::new()),
            _ => None,
        }));
        assert!(reduced_motion_with(|key| match key {
            "NO_MOTION" => Some(OsString::from("1")),
            _ => None,
        }));
        assert!(reduced_motion_with(|key| match key {
            "REDUCED_MOTION" => Some(OsString::from("1")),
            _ => None,
        }));
        assert!(reduced_motion_with(|key| match key {
            "NO_MOTION" | "REDUCED_MOTION" => Some(OsString::from("1")),
            _ => None,
        }));
        assert!(reduced_motion_with(|key| match key {
            "NO_MOTION" => Some(OsString::from("true")),
            _ => None,
        }));
        assert!(reduced_motion_with(|key| match key {
            "REDUCED_MOTION" => Some(OsString::from("0")),
            _ => None,
        }));
    }

    #[test]
    fn resolve_reduced_motion_combines_config_and_env() {
        assert!(!resolve_reduced_motion(false, false));
        assert!(resolve_reduced_motion(true, false));
        assert!(resolve_reduced_motion(false, true));
        assert!(resolve_reduced_motion(true, true));
    }
}
