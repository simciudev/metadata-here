use std::ffi::OsString;
use std::path::PathBuf;

/// What a launch of the app was asked to do.
#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    /// Opens the window, inspecting these files and folders right away.
    Open(Vec<PathBuf>),
    /// Adds the context menu entry for the current user and exits.
    RegisterContextMenu,
    /// Removes the context menu entry for the current user and exits.
    UnregisterContextMenu,
}

impl Command {
    /// Parses the arguments after the program name.
    pub fn parse(args: impl IntoIterator<Item = OsString>) -> Command {
        let mut paths = Vec::new();
        for arg in args {
            match arg.to_str() {
                Some("--register-context-menu") => return Command::RegisterContextMenu,
                Some("--unregister-context-menu") => return Command::UnregisterContextMenu,
                Some(flag) if flag.starts_with("-psn_") => {}
                _ => paths.push(PathBuf::from(repair_quote(arg))),
            }
        }
        Command::Open(paths)
    }
}

/// Explorer wraps a path in quotes without escaping its trailing backslash, so a drive
/// root (`"C:\"`) reaches the program as `C:"`. Gives back the path that was meant.
fn repair_quote(arg: OsString) -> OsString {
    let Some(text) = arg.to_str() else { return arg };
    let Some(path) = text.strip_suffix('"') else { return arg };
    if path.ends_with(':') { OsString::from(format!("{path}\\")) } else { OsString::from(path) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Command {
        Command::parse(args.iter().map(OsString::from))
    }

    #[test]
    fn paths_open_the_window() {
        assert_eq!(parse(&["a.jpg", "dir"]), Command::Open(vec!["a.jpg".into(), "dir".into()]));
        assert_eq!(parse(&[]), Command::Open(vec![]));
    }

    #[test]
    fn integration_flags_win_over_paths() {
        assert_eq!(parse(&["a.jpg", "--register-context-menu"]), Command::RegisterContextMenu);
        assert_eq!(parse(&["--unregister-context-menu"]), Command::UnregisterContextMenu);
    }

    #[test]
    fn a_drive_root_mangled_by_the_shell_is_repaired() {
        assert_eq!(parse(&["C:\""]), Command::Open(vec!["C:\\".into()]));
        assert_eq!(parse(&["D:\\photos\""]), Command::Open(vec!["D:\\photos".into()]));
        assert_eq!(parse(&["D:\\photos"]), Command::Open(vec!["D:\\photos".into()]));
    }

    #[test]
    fn finder_process_serial_numbers_are_ignored() {
        assert_eq!(parse(&["-psn_0_12345", "a.pdf"]), Command::Open(vec!["a.pdf".into()]));
    }
}
