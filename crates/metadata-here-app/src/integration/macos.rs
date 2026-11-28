//! The macOS Quick Action: a generated Automator workflow that runs the app
//! with the selected files as arguments.
//!
//! Compiled on every platform so the Windows build type-checks it; only macOS
//! calls into it. It has not been run on macOS.

use std::path::PathBuf;

const INFO_PLIST: &str = include_str!("../../../../integrations/macos/Info.plist");
const DOCUMENT_WFLOW: &str = include_str!("../../../../integrations/macos/document.wflow");
const WORKFLOW_NAME: &str = "Inspect with metadata.workflow";

pub fn register() -> std::io::Result<()> {
    use std::{env, fs};

    let exe = env::current_exe()?.display().to_string();
    let contents = workflow_dir()?.join("Contents");
    fs::create_dir_all(&contents)?;
    fs::write(contents.join("Info.plist"), render_info_plist())?;
    fs::write(contents.join("document.wflow"), render_document(&exe))?;
    refresh_services();
    Ok(())
}

pub fn unregister() -> std::io::Result<()> {
    match std::fs::remove_dir_all(workflow_dir()?) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    refresh_services();
    Ok(())
}

pub fn is_registered() -> bool {
    workflow_dir().map(|dir| dir.join("Contents/document.wflow").exists()).unwrap_or(false)
}

fn refresh_services() {
    let _ = std::process::Command::new("/System/Library/CoreServices/pbs").arg("-update").status();
}

/// `~/Library/Services/Inspect with metadata.workflow`.
pub fn workflow_dir() -> std::io::Result<PathBuf> {
    let home = std::env::var_os("HOME").ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "HOME is not set"))?;
    Ok(PathBuf::from(home).join("Library/Services").join(WORKFLOW_NAME))
}

pub fn render_info_plist() -> String {
    INFO_PLIST.replace("{{MENU_TEXT}}", &xml_escape(super::MENU_TEXT))
}

/// The Automator document whose shell step runs the app with the selected files as arguments.
pub fn render_document(exe: &str) -> String {
    let command = format!("{} \"$@\" >/dev/null 2>&1 &", shell_quote(exe));
    DOCUMENT_WFLOW.replace("{{COMMAND}}", &xml_escape(&command))
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', r"'\''"))
}

fn xml_escape(value: &str) -> String {
    value.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn document_runs_the_quoted_executable_with_all_arguments() {
        let document = render_document("/Applications/Plain's & co.app/Contents/MacOS/metadata-here");
        assert!(
            document
                .contains("&apos;/Applications/Plain&apos;\\&apos;&apos;s &amp; co.app/Contents/MacOS/metadata-here&apos; &quot;$@&quot;")
        );
        assert!(!document.contains("{{"));
    }

    #[test]
    fn info_plist_offers_the_service_for_files() {
        let plist = render_info_plist();
        assert!(plist.contains("<string>Inspect with metadata</string>"));
        assert!(plist.contains("public.item"));
        assert!(!plist.contains("{{"));
    }

    #[test]
    fn the_workflow_lives_in_the_user_services_folder() {
        if let Ok(dir) = workflow_dir() {
            assert!(dir.ends_with("Library/Services/Inspect with metadata.workflow"));
        }
    }
}
