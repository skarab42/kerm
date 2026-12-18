//! Non-interactive `--update` CLI status formatting and printing shared by `kerm` TUI binaries.

use std::path::Path;

use kerm_core::update::{CliUpdateResult, UpdateError, run_cli_update_flow};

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
    use kerm_core::update::{CliUpdateResult, InstallOrigin};

    use super::format_cli_update_line;

    fn mock_tr(key: &str) -> String {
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
                mock_tr,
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
                mock_tr,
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
                mock_tr,
            ),
            "Dev 0.1.8 -> 0.2.0"
        );
        assert_eq!(
            format_cli_update_line(
                &CliUpdateResult::Installed {
                    version: "0.2.0".to_owned(),
                },
                "kerm-chat",
                mock_tr,
            ),
            "Installed 0.2.0"
        );
    }
}
