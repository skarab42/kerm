//! Installation origin detection to determine whether in-place self-update is appropriate.

use std::{fs, io, path::Path};

use directories::BaseDirs;
use tracing::warn;

/// Detected installation method of the currently running executable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallOrigin {
    /// Installed via a `cargo-dist` shell/PowerShell installer (receipt present).
    CargoDist,
    /// Standalone prebuilt binary placed manually outside managed package trees.
    Standalone,
    /// Installed in the Nix store (`/nix/store/`).
    Nix,
    /// Installed via Homebrew (`/Cellar/`, `/homebrew/`, or `/opt/homebrew/`).
    Homebrew,
    /// Installed via `cargo install` (present in `~/.cargo/bin` and `~/.cargo/.crates2.json`).
    CargoInstall,
    /// Local development build inside a Cargo `target/debug` or `target/release` directory.
    DevBuild,
}

impl InstallOrigin {
    /// Returns `true` when in-place binary self-replacement is supported for this origin.
    #[must_use]
    pub const fn can_self_update(self) -> bool {
        matches!(self, Self::CargoDist | Self::Standalone)
    }

    /// Returns the package-manager upgrade command for externally managed installs, or `None`
    /// for self-updatable binaries and local development builds.
    #[must_use]
    pub fn upgrade_command(self, app_name: &str) -> Option<String> {
        match self {
            Self::Nix => Some("nix profile upgrade".to_owned()),
            Self::Homebrew => Some("brew upgrade kerm".to_owned()),
            Self::CargoInstall => Some(format!("cargo install --force {app_name}")),
            Self::CargoDist | Self::Standalone | Self::DevBuild => None,
        }
    }
}

/// Detects the installation origin of the currently running executable, falling back to
/// [`InstallOrigin::Standalone`] if `current_exe()` cannot be resolved.
#[must_use]
pub fn detect_current_install_origin(app_name: &str) -> InstallOrigin {
    match std::env::current_exe() {
        Ok(exe) => detect_install_origin(app_name, &exe),
        Err(err) => {
            warn!(error = %err, "failed to resolve current executable path during origin detection");
            InstallOrigin::Standalone
        }
    }
}

/// Detects how `app_name` at `exe_path` was installed by inspecting path conventions,
/// `cargo-dist` install receipts, and `~/.cargo/.crates2.json`.
#[must_use]
pub fn detect_install_origin(app_name: &str, exe_path: &Path) -> InstallOrigin {
    let has_receipt = has_cargo_dist_receipt(app_name);
    let in_crates2_json = is_in_cargo_crates2(app_name);
    detect_install_origin_with(exe_path, has_receipt, in_crates2_json)
}

/// Pure, testable variant of [`detect_install_origin`] with explicit receipt and Cargo registry flags.
#[must_use]
pub fn detect_install_origin_with(
    exe_path: &Path,
    has_receipt: bool,
    in_crates2_json: bool,
) -> InstallOrigin {
    let normalized = exe_path.to_string_lossy().replace('\\', "/");
    if normalized.contains("/nix/store/") {
        return InstallOrigin::Nix;
    }
    if normalized.contains("/Cellar/")
        || normalized.contains("/homebrew/")
        || normalized.contains("/opt/homebrew/")
    {
        return InstallOrigin::Homebrew;
    }
    if normalized.contains("/target/debug/") || normalized.contains("/target/release/") {
        return InstallOrigin::DevBuild;
    }
    if has_receipt {
        return InstallOrigin::CargoDist;
    }
    if in_crates2_json && normalized.contains("/.cargo/bin/") {
        return InstallOrigin::CargoInstall;
    }
    InstallOrigin::Standalone
}

/// Checks whether a `cargo-dist` receipt (`<app>-receipt.json`) exists in standard OS locations.
fn has_cargo_dist_receipt(app_name: &str) -> bool {
    let Some(base) = BaseDirs::new() else {
        return false;
    };
    let receipt_name = format!("{app_name}-receipt.json");
    let candidates = [
        base.config_dir().join(app_name).join(&receipt_name),
        base.data_local_dir().join(app_name).join(&receipt_name),
        base.home_dir()
            .join(".config")
            .join(app_name)
            .join(&receipt_name),
    ];
    candidates.iter().any(|path| path.is_file())
}

/// Checks whether `~/.cargo/.crates2.json` lists `app_name` as an installed Cargo package.
fn is_in_cargo_crates2(app_name: &str) -> bool {
    let Some(base) = BaseDirs::new() else {
        return false;
    };
    let path = base.home_dir().join(".cargo").join(".crates2.json");
    let raw = match fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return false,
        Err(err) => {
            warn!(
                filename = %crate::log_filename(&path),
                error = %err,
                "failed to read ~/.cargo/.crates2.json during install origin detection"
            );
            return false;
        }
    };
    crates2_contains_package(&raw, app_name)
}

/// Parses `.crates2.json` content and returns `true` if `installs` contains `app_name`.
pub(crate) fn crates2_contains_package(json: &str, app_name: &str) -> bool {
    let parsed: serde_json::Value = match serde_json::from_str(json) {
        Ok(val) => val,
        Err(err) => {
            warn!(error = %err, "malformed ~/.cargo/.crates2.json; ignoring");
            return false;
        }
    };
    parsed
        .get("installs")
        .and_then(serde_json::Value::as_object)
        .is_some_and(|installs| {
            installs
                .keys()
                .any(|key| key.split_whitespace().next() == Some(app_name))
        })
}
