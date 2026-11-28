//! Gives the Windows executable its icon and the version details Explorer shows under
//! Properties. The manifest is not set here: GPUI already embeds one (DPI awareness
//! included), and a second would fail the link with CVT1100.

fn main() {
    #[cfg(windows)]
    {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("assets/metadata-here.ico");
        resource.set("ProductName", "metadata");
        resource.set("FileDescription", "metadata: see and remove hidden file metadata");
        resource.set("InternalName", "metadata-here");
        resource.set("OriginalFilename", "metadata-here.exe");
        resource.set("LegalCopyright", "metadata contributors. MIT OR Apache-2.0");
        if let Err(error) = resource.compile() {
            println!("cargo:warning=could not embed the app resources: {error}");
        }
    }
    println!("cargo:rerun-if-changed=assets/metadata-here.ico");
    println!("cargo:rerun-if-changed=build.rs");
}
