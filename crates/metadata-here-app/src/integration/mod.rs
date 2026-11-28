//! "Inspect with metadata" in the file manager's context menu.

use std::io;

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod macos;
#[cfg(windows)]
mod windows;

/// The menu entry people see in Explorer or Finder.
pub const MENU_TEXT: &str = "Inspect with metadata";

/// The label of the app setting that toggles the integration.
pub fn setting_label() -> &'static str {
    if cfg!(target_os = "macos") { "Show in Finder Quick Actions" } else { "Show in Explorer context menu" }
}

/// Adds the entry for the current user, pointing at this executable.
pub fn register() -> io::Result<()> {
    #[cfg(windows)]
    return windows::register();
    #[cfg(target_os = "macos")]
    return macos::register();
    #[cfg(not(any(windows, target_os = "macos")))]
    return Err(unsupported());
}

/// Removes exactly what [`register`] added.
pub fn unregister() -> io::Result<()> {
    #[cfg(windows)]
    return windows::unregister();
    #[cfg(target_os = "macos")]
    return macos::unregister();
    #[cfg(not(any(windows, target_os = "macos")))]
    return Err(unsupported());
}

pub fn is_registered() -> bool {
    #[cfg(windows)]
    return windows::is_registered();
    #[cfg(target_os = "macos")]
    return macos::is_registered();
    #[cfg(not(any(windows, target_os = "macos")))]
    return false;
}

#[cfg(not(any(windows, target_os = "macos")))]
fn unsupported() -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, "context menu integration is available on Windows and macOS")
}
