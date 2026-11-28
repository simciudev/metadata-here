use std::fmt::Display;

use crate::FileFormat;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("unsupported file type")]
    Unsupported,
    #[error("{format} file is malformed: {reason}")]
    Malformed { format: FileFormat, reason: String },
    #[error("{0} file is encrypted or password protected")]
    Encrypted(FileFormat),
    #[error("{tool} failed: {reason}")]
    External { tool: &'static str, reason: String },
    #[error("cleaned output failed verification: {0}")]
    Verification(String),
    #[error("report signing failed: {0}")]
    Signing(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

impl Error {
    pub fn malformed(format: FileFormat, reason: impl Display) -> Self {
        Self::Malformed { format, reason: reason.to_string() }
    }
}

pub type Result<T> = std::result::Result<T, Error>;
