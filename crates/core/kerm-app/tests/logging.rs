//! Integration test for `kerm_app::logging::init` with a bare relative log filename.
//!
//! Runs in its own test binary because `logging::init` installs the process-global
//! `tracing_subscriber` and this test changes the process working directory.

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

struct TempCwdGuard {
    previous_cwd: PathBuf,
    temp_dir: PathBuf,
}

impl TempCwdGuard {
    fn enter(prefix: &str) -> io::Result<Self> {
        let previous_cwd = std::env::current_dir()?;
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        let temp_dir =
            std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&temp_dir)?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&temp_dir, fs::Permissions::from_mode(0o755))?;
        }

        std::env::set_current_dir(&temp_dir)?;
        Ok(Self {
            previous_cwd,
            temp_dir,
        })
    }

    fn path(&self) -> &Path {
        &self.temp_dir
    }
}

impl Drop for TempCwdGuard {
    fn drop(&mut self) {
        if let Err(err) = std::env::set_current_dir(&self.previous_cwd) {
            eprintln!("failed to restore working directory: {err}");
        }
        if let Err(err) = fs::remove_dir_all(&self.temp_dir) {
            eprintln!(
                "failed to remove temp directory {}: {err}",
                self.temp_dir.display()
            );
        }
    }
}

#[test]
fn bare_relative_log_filename_succeeds_and_preserves_cwd_permissions() -> io::Result<()> {
    let cwd = TempCwdGuard::enter("kerm-logging-bare")?;
    let relative = Path::new("kerm-bare.log");

    let (guard, resolved_path) = kerm_app::logging::init("kerm-test", Some(relative), "info")?;
    assert_eq!(resolved_path, relative);
    drop(guard);

    let created = cwd.path().join(relative);
    assert!(
        created.is_file(),
        "expected log file at {}",
        created.display()
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let dir_mode = fs::metadata(cwd.path())?.permissions().mode() & 0o777;
        assert_eq!(
            dir_mode, 0o755,
            "existing working directory permissions must not change"
        );
        let file_mode = fs::metadata(&created)?.permissions().mode() & 0o777;
        assert_eq!(
            file_mode, 0o600,
            "log file must be restricted to owner-only"
        );
    }

    Ok(())
}
