use std::env;
use std::io;
use std::ptr;

use metadata_here::FileFormat;
use windows_sys::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

use super::MENU_TEXT;

const VERB: &str = "MetadataHere";
const DIRECTORY_KEY: &str = r"Software\Classes\Directory\shell\MetadataHere";
/// Right-clicking the empty space inside an open folder: `%V` is that folder.
const BACKGROUND_KEY: &str = r"Software\Classes\Directory\Background\shell\MetadataHere";

pub fn register() -> io::Result<()> {
    let exe = env::current_exe()?.display().to_string();
    let user = RegKey::predef(HKEY_CURRENT_USER);
    for path in verb_keys() {
        let (verb, _) = user.create_subkey(&path)?;
        verb.set_value("MUIVerb", &MENU_TEXT)?;
        verb.set_value("Icon", &format!("{exe},0"))?;
        verb.set_value("MultiSelectModel", &"Player")?;
        let (command, _) = verb.create_subkey("command")?;
        command.set_value("", &command_for(&path, &exe))?;
    }
    notify_shell();
    Ok(())
}

pub fn unregister() -> io::Result<()> {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    for path in verb_keys() {
        match user.delete_subkey_all(&path) {
            Ok(()) => remove_empty_parents(&user, &path),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    notify_shell();
    Ok(())
}

pub fn is_registered() -> bool {
    RegKey::predef(HKEY_CURRENT_USER).open_subkey(DIRECTORY_KEY).is_ok()
}

/// One verb per supported extension, plus one for folders and one for a folder's background.
pub fn verb_keys() -> Vec<String> {
    let mut keys: Vec<String> = FileFormat::ALL
        .iter()
        .flat_map(|format| format.extensions())
        .map(|ext| format!(r"Software\Classes\SystemFileAssociations\.{ext}\shell\{VERB}"))
        .collect();
    keys.push(DIRECTORY_KEY.into());
    keys.push(BACKGROUND_KEY.into());
    keys
}

/// The folder background hands over the folder as `%V`; everything else as `%1`.
fn command_for(key: &str, exe: &str) -> String {
    if key == BACKGROUND_KEY { format!("\"{exe}\" \"%V\"") } else { command_line(exe) }
}

pub fn command_line(exe: &str) -> String {
    format!("\"{exe}\" \"%1\"")
}

/// Deletes the keys registering created above the verb (`shell`, `.ext`, `Background`,
/// `Directory`), each only once it holds nothing else, and never the shared roots.
fn remove_empty_parents(user: &RegKey, verb_path: &str) {
    let mut path = verb_path;
    while let Some((parent, _)) = path.rsplit_once('\\') {
        let name = parent.rsplit('\\').next().unwrap_or(parent);
        if name == "Classes" || name == "SystemFileAssociations" || !delete_if_empty(user, parent) {
            return;
        }
        path = parent;
    }
}

fn delete_if_empty(user: &RegKey, path: &str) -> bool {
    let Ok(key) = user.open_subkey(path) else { return false };
    let empty = key.enum_keys().next().is_none() && key.enum_values().next().is_none();
    empty && user.delete_subkey(path).is_ok()
}

fn notify_shell() {
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as _, SHCNF_IDLIST, ptr::null(), ptr::null()) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_extension_and_folders_get_a_verb() {
        let keys = verb_keys();
        let extensions: usize = FileFormat::ALL.iter().map(|f| f.extensions().len()).sum();
        assert_eq!(keys.len(), extensions + 2);
        assert!(keys.contains(&r"Software\Classes\SystemFileAssociations\.jpg\shell\MetadataHere".to_string()));
        assert!(keys.contains(&DIRECTORY_KEY.to_string()));
        assert_eq!(keys.last().map(String::as_str), Some(BACKGROUND_KEY));
    }

    #[test]
    fn the_folder_background_passes_the_folder_as_percent_v() {
        let exe = r"C:\Apps\metadata-here.exe";
        assert_eq!(command_for(BACKGROUND_KEY, exe), r#""C:\Apps\metadata-here.exe" "%V""#);
        assert_eq!(command_for(DIRECTORY_KEY, exe), r#""C:\Apps\metadata-here.exe" "%1""#);
    }

    #[test]
    fn command_quotes_the_executable_and_the_file() {
        assert_eq!(command_line(r"C:\Program Files\metadata\metadata-here.exe"), r#""C:\Program Files\metadata\metadata-here.exe" "%1""#);
    }
}
