//! UI-agnostic self-update state machine and non-interactive `--update` CLI status formatting
//! shared across all `kerm` frontends.

use std::path::Path;

use kerm_core::{
    InstallOrigin, ReleaseInfo, UpdateCheckFrequency, UpdateCheckOutcome, UpdateEvent,
    update::{CliUpdateResult, UpdateError, run_cli_update_flow},
};

use crate::text::sanitize_display_text;

/// Active phase of the interactive `/update` workflow (UI-agnostic, no scroll/layout state).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdatePhase {
    /// Checking `GitHub` Releases for a newer version.
    Checking,
    /// Current binary is already on the latest published release.
    UpToDate {
        /// Currently running version string (without leading `v`).
        current: String,
    },
    /// A newer release is available.
    Available {
        /// Currently running version string (without leading `v`).
        current: String,
        /// Resolved release metadata and Markdown release notes.
        release: Box<ReleaseInfo>,
        /// Detected installation origin (controls self-update vs. managed hint).
        origin: InstallOrigin,
    },
    /// Downloading, verifying, and replacing the binary in place.
    Installing {
        /// Target version being installed (without leading `v`).
        target_version: String,
    },
    /// Binary replacement completed; user must restart to run the new version.
    Installed {
        /// Newly installed version string (without leading `v`).
        version: String,
    },
    /// Checking or installing failed with a user-facing error message.
    Error {
        /// Sanitized error summary shown to the user.
        message: String,
    },
}

impl UpdatePhase {
    /// Returns `true` while an asynchronous operation (`Checking` or `Installing`) is in flight.
    #[must_use]
    pub const fn is_busy(&self) -> bool {
        matches!(self, Self::Checking | Self::Installing { .. })
    }

    /// Returns `true` when an available release can be installed in place.
    #[must_use]
    pub const fn can_install(&self) -> bool {
        matches!(self, Self::Available { origin, .. } if origin.can_self_update())
    }

    /// Transitions from [`Self::Available`] into [`Self::Installing`] when the installation
    /// origin supports in-place self-updates, returning the cloned [`ReleaseInfo`] to install.
    pub fn begin_install(&mut self) -> Option<Box<ReleaseInfo>> {
        let Self::Available {
            release, origin, ..
        } = self
        else {
            return None;
        };
        if !origin.can_self_update() {
            return None;
        }
        let cloned = release.clone();
        *self = Self::Installing {
            target_version: cloned.version.clone(),
        };
        Some(cloned)
    }
}

/// Formats a compact status-strip update badge (`↑ vX.Y.Z`) with display sanitization.
#[must_use]
pub fn format_update_badge(version: &str) -> String {
    format!("↑ v{}", sanitize_display_text(version))
}

/// Applies an async [`UpdateEvent`] to `available_version`, returning the next [`UpdatePhase`]
/// when the event produces a phase transition.
pub fn apply_update_event(
    freq: UpdateCheckFrequency,
    available_version: &mut Option<String>,
    event: UpdateEvent,
) -> Option<UpdatePhase> {
    match event {
        UpdateEvent::PassiveAvailable(version) => {
            if freq != UpdateCheckFrequency::Off {
                *available_version = Some(version);
            }
            None
        }
        UpdateEvent::CheckCompleted(result) => {
            Some(apply_update_check_outcome(available_version, result))
        }
        UpdateEvent::InstallCompleted(result) => {
            Some(apply_update_install_outcome(available_version, result))
        }
    }
}

/// Applies a completed manual update check outcome to `available_version` and returns the next
/// [`UpdatePhase`].
pub fn apply_update_check_outcome(
    available_version: &mut Option<String>,
    result: Result<UpdateCheckOutcome, String>,
) -> UpdatePhase {
    match result {
        Ok(UpdateCheckOutcome::UpToDate { current }) => {
            *available_version = None;
            UpdatePhase::UpToDate { current }
        }
        Ok(UpdateCheckOutcome::Available {
            current,
            release,
            origin,
        }) => {
            *available_version = Some(release.version.clone());
            UpdatePhase::Available {
                current,
                release,
                origin,
            }
        }
        Err(message) => UpdatePhase::Error { message },
    }
}

/// Applies a completed in-place update installation outcome to `available_version` and returns
/// the next [`UpdatePhase`].
pub fn apply_update_install_outcome(
    available_version: &mut Option<String>,
    result: Result<String, String>,
) -> UpdatePhase {
    match result {
        Ok(version) => {
            *available_version = None;
            UpdatePhase::Installed { version }
        }
        Err(message) => UpdatePhase::Error { message },
    }
}

/// Runs the non-interactive `--update` CLI workflow and prints localized status lines using `tr`
/// to resolve `update.cli_*` template strings (`%{version}`, `%{current}`, `%{latest}`, `%{cmd}`).
///
/// # Errors
///
/// Returns [`UpdateError`] if the update check, download, verification, or replacement fails.
pub async fn run_cli_update_printed(
    app: (&'static str, &'static str),
    state_path: &Path,
    tr: impl Fn(&str) -> String,
) -> Result<(), UpdateError> {
    let result = run_cli_update_flow(app, state_path, |rel| {
        let msg = subst(&tr("update.cli_downloading"), "version", &rel.version);
        println!("{msg}");
    })
    .await?;
    let line = format_cli_update_line(&result, app.0, tr);
    println!("{line}");
    Ok(())
}

/// Formats a [`CliUpdateResult`] using localized template strings (`version`, `current`,
/// `latest`, `cmd`) looked up via `tr`.
#[must_use]
pub fn format_cli_update_line(
    result: &CliUpdateResult,
    app_name: &str,
    tr: impl Fn(&str) -> String,
) -> String {
    match result {
        CliUpdateResult::UpToDate { current } => {
            subst(&tr("update.cli_up_to_date"), "version", current)
        }
        CliUpdateResult::Managed {
            current,
            latest,
            origin,
        } => {
            let tpl = origin.upgrade_command(app_name).map_or_else(
                || tr("update.cli_managed_dev"),
                |cmd| subst(&tr("update.cli_managed_cmd"), "cmd", &cmd),
            );
            subst(&subst(&tpl, "current", current), "latest", latest)
        }
        CliUpdateResult::Installed { version } => {
            subst(&tr("update.cli_installed"), "version", version)
        }
    }
}

fn subst(template: &str, key: &str, value: &str) -> String {
    template.replace(&format!("%{{{key}}}"), value)
}

#[cfg(test)]
mod tests {
    use kerm_core::{
        InstallOrigin, ReleaseInfo, UpdateCheckFrequency, UpdateCheckOutcome, UpdateEvent,
        update::CliUpdateResult,
    };

    use super::{UpdatePhase, apply_update_event, format_cli_update_line, format_update_badge};

    fn sample_release(version: &str) -> Box<ReleaseInfo> {
        Box::new(ReleaseInfo {
            version: version.to_owned(),
            tag_name: format!("v{version}"),
            html_url: format!("https://github.com/skarab42/kerm/releases/tag/v{version}"),
            body: "## Changes\n- Fixes".to_owned(),
            asset_name: format!("kerm-chat-v{version}.tar.xz"),
            asset_url: format!(
                "https://github.com/skarab42/kerm/releases/download/v{version}/kerm-chat.tar.xz"
            ),
            checksum_url: format!(
                "https://github.com/skarab42/kerm/releases/download/v{version}/kerm-chat.tar.xz.sha256"
            ),
        })
    }

    fn available_phase(origin: InstallOrigin) -> UpdatePhase {
        UpdatePhase::Available {
            current: "0.1.8".to_owned(),
            release: sample_release("0.2.0"),
            origin,
        }
    }

    #[test]
    fn is_busy_reports_only_in_flight_phases() {
        assert!(UpdatePhase::Checking.is_busy());
        assert!(
            UpdatePhase::Installing {
                target_version: "0.2.0".to_owned(),
            }
            .is_busy()
        );
        assert!(
            !UpdatePhase::UpToDate {
                current: "0.1.8".to_owned(),
            }
            .is_busy()
        );
        assert!(!available_phase(InstallOrigin::CargoDist).is_busy());
        assert!(
            !UpdatePhase::Installed {
                version: "0.2.0".to_owned(),
            }
            .is_busy()
        );
        assert!(
            !UpdatePhase::Error {
                message: "boom".to_owned(),
            }
            .is_busy()
        );
    }

    #[test]
    fn can_install_matches_self_updatable_origins_only() {
        for origin in [InstallOrigin::CargoDist, InstallOrigin::Standalone] {
            assert!(available_phase(origin).can_install());
        }
        for origin in [
            InstallOrigin::Homebrew,
            InstallOrigin::Nix,
            InstallOrigin::CargoInstall,
            InstallOrigin::DevBuild,
        ] {
            assert!(!available_phase(origin).can_install());
        }
        assert!(!UpdatePhase::Checking.can_install());
        assert!(
            !UpdatePhase::UpToDate {
                current: "0.1.8".to_owned(),
            }
            .can_install()
        );
        assert!(
            !UpdatePhase::Installing {
                target_version: "0.2.0".to_owned(),
            }
            .can_install()
        );
        assert!(
            !UpdatePhase::Installed {
                version: "0.2.0".to_owned(),
            }
            .can_install()
        );
        assert!(
            !UpdatePhase::Error {
                message: "boom".to_owned(),
            }
            .can_install()
        );
    }

    #[test]
    fn begin_install_transitions_self_updatable_origins_to_installing() {
        for origin in [InstallOrigin::CargoDist, InstallOrigin::Standalone] {
            let mut phase = available_phase(origin);
            let release = phase.begin_install();
            assert_eq!(release, Some(sample_release("0.2.0")));
            assert_eq!(
                phase,
                UpdatePhase::Installing {
                    target_version: "0.2.0".to_owned(),
                }
            );
        }
    }

    #[test]
    fn begin_install_rejects_managed_and_non_available_phases_without_mutating() {
        for origin in [
            InstallOrigin::Homebrew,
            InstallOrigin::Nix,
            InstallOrigin::CargoInstall,
            InstallOrigin::DevBuild,
        ] {
            let mut phase = available_phase(origin);
            let original = phase.clone();
            assert_eq!(phase.begin_install(), None);
            assert_eq!(phase, original);
        }

        for mut phase in [
            UpdatePhase::Checking,
            UpdatePhase::UpToDate {
                current: "0.1.8".to_owned(),
            },
            UpdatePhase::Installing {
                target_version: "0.2.0".to_owned(),
            },
            UpdatePhase::Installed {
                version: "0.2.0".to_owned(),
            },
            UpdatePhase::Error {
                message: "boom".to_owned(),
            },
        ] {
            let original = phase.clone();
            assert_eq!(phase.begin_install(), None);
            assert_eq!(phase, original);
        }
    }

    #[test]
    fn apply_update_event_passive_available_respects_frequency() {
        let mut available_version = None;
        let phase = apply_update_event(
            UpdateCheckFrequency::Off,
            &mut available_version,
            UpdateEvent::PassiveAvailable("0.2.0".to_owned()),
        );
        assert_eq!(phase, None);
        assert_eq!(available_version, None);

        let phase = apply_update_event(
            UpdateCheckFrequency::Daily,
            &mut available_version,
            UpdateEvent::PassiveAvailable("0.2.0".to_owned()),
        );
        assert_eq!(phase, None);
        assert_eq!(available_version.as_deref(), Some("0.2.0"));
    }

    #[test]
    fn apply_update_event_check_completed_updates_version_and_phase() {
        let mut available_version = None;
        let phase = apply_update_event(
            UpdateCheckFrequency::Daily,
            &mut available_version,
            UpdateEvent::CheckCompleted(Ok(UpdateCheckOutcome::Available {
                current: "0.1.8".to_owned(),
                release: sample_release("0.2.0"),
                origin: InstallOrigin::Standalone,
            })),
        );
        assert_eq!(available_version.as_deref(), Some("0.2.0"));
        assert_eq!(phase, Some(available_phase(InstallOrigin::Standalone)));

        let err_phase = apply_update_event(
            UpdateCheckFrequency::Daily,
            &mut available_version,
            UpdateEvent::CheckCompleted(Err("network timeout".to_owned())),
        );
        assert_eq!(available_version.as_deref(), Some("0.2.0"));
        assert_eq!(
            err_phase,
            Some(UpdatePhase::Error {
                message: "network timeout".to_owned(),
            })
        );

        let up_to_date = apply_update_event(
            UpdateCheckFrequency::Daily,
            &mut available_version,
            UpdateEvent::CheckCompleted(Ok(UpdateCheckOutcome::UpToDate {
                current: "0.2.0".to_owned(),
            })),
        );
        assert_eq!(available_version, None);
        assert_eq!(
            up_to_date,
            Some(UpdatePhase::UpToDate {
                current: "0.2.0".to_owned(),
            })
        );
    }

    #[test]
    fn apply_update_event_install_completed_updates_version_and_phase() {
        let mut available_version = Some("0.2.0".to_owned());
        let err_phase = apply_update_event(
            UpdateCheckFrequency::Daily,
            &mut available_version,
            UpdateEvent::InstallCompleted(Err("checksum mismatch".to_owned())),
        );
        assert_eq!(available_version.as_deref(), Some("0.2.0"));
        assert_eq!(
            err_phase,
            Some(UpdatePhase::Error {
                message: "checksum mismatch".to_owned(),
            })
        );

        let ok_phase = apply_update_event(
            UpdateCheckFrequency::Daily,
            &mut available_version,
            UpdateEvent::InstallCompleted(Ok("0.2.0".to_owned())),
        );
        assert_eq!(available_version, None);
        assert_eq!(
            ok_phase,
            Some(UpdatePhase::Installed {
                version: "0.2.0".to_owned(),
            })
        );
    }

    #[test]
    fn format_update_badge_prefixes_and_sanitizes_version() {
        assert_eq!(format_update_badge("0.2.0"), "↑ v0.2.0");
        assert_eq!(format_update_badge("0.2.0\x1b[31m"), "↑ v0.2.0");
        assert_eq!(format_update_badge("0.2.0\r\n"), "↑ v0.2.0  ");
    }

    fn mock_cli_tr(key: &str) -> String {
        match key {
            "update.cli_up_to_date" => "Up to date (%{version})".to_owned(),
            "update.cli_managed_dev" => "Dev %{current} -> %{latest}".to_owned(),
            "update.cli_managed_cmd" => "Upgrade %{current} -> %{latest}: %{cmd}".to_owned(),
            "update.cli_installed" => "Installed %{version}".to_owned(),
            other => other.to_owned(),
        }
    }

    #[test]
    fn format_cli_update_line_formats_all_variants() {
        assert_eq!(
            format_cli_update_line(
                &CliUpdateResult::UpToDate {
                    current: "0.1.8".to_owned(),
                },
                "kerm-chat",
                mock_cli_tr,
            ),
            "Up to date (0.1.8)"
        );
        assert_eq!(
            format_cli_update_line(
                &CliUpdateResult::Managed {
                    current: "0.1.8".to_owned(),
                    latest: "0.2.0".to_owned(),
                    origin: InstallOrigin::Homebrew,
                },
                "kerm-chat",
                mock_cli_tr,
            ),
            "Upgrade 0.1.8 -> 0.2.0: brew upgrade kerm"
        );
        assert_eq!(
            format_cli_update_line(
                &CliUpdateResult::Managed {
                    current: "0.1.8".to_owned(),
                    latest: "0.2.0".to_owned(),
                    origin: InstallOrigin::DevBuild,
                },
                "kerm-chat",
                mock_cli_tr,
            ),
            "Dev 0.1.8 -> 0.2.0"
        );
        assert_eq!(
            format_cli_update_line(
                &CliUpdateResult::Installed {
                    version: "0.2.0".to_owned(),
                },
                "kerm-chat",
                mock_cli_tr,
            ),
            "Installed 0.2.0"
        );
    }
}
