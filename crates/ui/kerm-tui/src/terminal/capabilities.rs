//! Startup terminal capability snapshot shared across `kerm` TUI apps.

use crate::{
    GraphicsProtocol, NotifyCapabilities, Theme, reduced_motion, resolve_reduced_motion,
    supports_osc8_hyperlinks,
};

/// Environment-detected terminal capabilities resolved once during TUI startup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalCapabilities {
    /// Monochrome mode requested via non-empty `NO_COLOR`.
    pub monochrome: bool,
    /// Reduced-motion accessibility mode resolved from persisted config and environment.
    pub reduced_motion: bool,
    /// Best supported image rendering protocol.
    pub graphics_protocol: GraphicsProtocol,
    /// Whether OSC 8 clickable terminal hyperlinks are supported.
    pub osc8_hyperlinks: bool,
    /// Detected desktop/terminal notification capabilities.
    pub notify_caps: NotifyCapabilities,
}

impl TerminalCapabilities {
    /// Detects terminal capabilities from the process environment, combining
    /// `config_reduced_motion` with `NO_MOTION` / `REDUCED_MOTION`.
    #[must_use]
    pub fn detect(config_reduced_motion: bool) -> Self {
        let monochrome = Theme::env_no_color();
        Self {
            monochrome,
            reduced_motion: resolve_reduced_motion(config_reduced_motion, reduced_motion()),
            graphics_protocol: GraphicsProtocol::detect(monochrome),
            osc8_hyperlinks: supports_osc8_hyperlinks(),
            notify_caps: NotifyCapabilities::from_env(),
        }
    }
}
