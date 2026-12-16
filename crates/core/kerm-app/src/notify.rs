//! Native OS desktop notifications via `notify-rust` on a dedicated OS thread.

/// Dispatches a native OS notification with already-sanitized `title` and `body` on a dedicated OS
/// thread so Linux `zbus` never calls `block_on` inside a Tokio worker thread.
pub fn send_native_os_notification(title: String, body: String) {
    let spawn = std::thread::Builder::new()
        .name("kerm-notify".to_owned())
        .spawn(move || {
            let mut notification = notify_rust::Notification::new();
            notification.appname("kerm").summary(&title).body(&body);
            if let Err(err) = notification.show() {
                tracing::debug!(error = %err, "native OS notification failed");
            }
        });
    if let Err(err) = spawn {
        tracing::warn!(error = %err, "failed to spawn native notification thread");
    }
}
