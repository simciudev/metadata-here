//! metadata with every bundled format handler registered.

use std::sync::Arc;

pub use metadata_here_core::*;

pub fn handlers() -> Vec<Arc<dyn FormatHandler>> {
    let mut handlers = metadata_here_image::handlers();
    handlers.extend(metadata_here_document::handlers());
    handlers.extend(metadata_here_media::handlers());
    handlers
}

/// An engine with all bundled handlers, the external tools found on this
/// machine, and the device's report signing key (created on first use).
pub fn default_engine() -> Result<Engine> {
    let mut builder = Engine::builder().handlers(handlers()).tools(ExternalTools::discover());
    if let Some(path) = ReportSigner::default_key_path() {
        builder = builder.signer(ReportSigner::load_or_create(&path)?);
    }
    Ok(builder.build())
}
