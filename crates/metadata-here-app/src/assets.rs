//! Assets compiled into the binary: the app needs no files beside the executable.

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        &[$((concat!("icons/", $name, ".svg"), include_bytes!(concat!("../assets/icons/", $name, ".svg")).as_slice())),*]
    };
}

const FILES: &[(&str, &[u8])] = icons![
    "audio",
    "chevron-right",
    "doc",
    "file",
    "folder",
    "folder-open",
    "image",
    "pdf",
    "ppt",
    "settings",
    "trash",
    "unfold-less",
    "unfold-more",
    "video",
    "xls",
];

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(FILES.iter().find(|(name, _)| *name == path).map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(FILES.iter().filter(|(name, _)| name.starts_with(path)).map(|(name, _)| SharedString::from(*name)).collect())
    }
}
