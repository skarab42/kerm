//! Native OS clipboard text copy via a persistent [`arboard::Clipboard`].

use std::{
    io,
    sync::{Mutex, PoisonError},
};

use arboard::Clipboard;

/// Process-wide OS clipboard handle kept alive across copies so Linux X11/Wayland selection
/// ownership persists after [`write_os_clipboard`] returns and rapid writes serialize cleanly.
static OS_CLIPBOARD: Mutex<Option<Clipboard>> = Mutex::new(None);

/// Copies UTF-8 `text` to the native OS clipboard via a persistent [`arboard::Clipboard`].
///
/// Reuses a process-wide clipboard handle so X11/Wayland selection ownership stays alive after
/// returning, and recreates the handle once if a stale display connection fails. Never logs or
/// exposes clipboard contents in error messages.
///
/// # Errors
///
/// Returns an [`io::Error`] if the OS clipboard is unavailable (e.g. headless SSH session) or
/// setting text fails.
pub fn write_os_clipboard(text: &str) -> io::Result<()> {
    let mut guard = OS_CLIPBOARD.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(clipboard) = guard.as_mut()
        && clipboard.set_text(text).is_ok()
    {
        return Ok(());
    }
    *guard = None;
    let mut clipboard = Clipboard::new().map_err(io::Error::other)?;
    clipboard.set_text(text).map_err(io::Error::other)?;
    *guard = Some(clipboard);
    drop(guard);
    Ok(())
}
