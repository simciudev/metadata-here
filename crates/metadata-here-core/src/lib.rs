//! Offline engine for detecting and removing hidden metadata.
//!
//! The engine is format-agnostic: every container format is implemented as a
//! [`FormatHandler`] in a separate crate and registered on an [`Engine`].

mod ai;
mod classify;
mod engine;
mod error;
mod external;
mod format;
mod handler;
mod model;
mod report;
mod source;
pub mod xmp;

pub use ai::{AiAssessment, AiSignal, AiVerdict, C2paStatus, assess};
pub use classify::classify;
pub use engine::{CleanOptions, Engine, EngineBuilder, FileInspection, OutputTarget, expand_paths};
pub use error::{Error, Result};
pub use external::ExternalTools;
pub use format::{FileFormat, MediaKind};
pub use handler::{FormatHandler, Input, SanitizeOptions, Sanitized};
pub use model::{Category, Entry, human_bytes};
pub use report::{CleanReport, FileDigest, ReportSignature, ReportSigner, Status, Verification};
