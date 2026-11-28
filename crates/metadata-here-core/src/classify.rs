use crate::Category;

/// Maps a metadata field to the privacy category a person cares about.
///
/// Handlers can override the result with [`crate::Entry::with_category`] when
/// they know better than a name-based guess.
pub fn classify(source: &str, name: &str) -> Category {
    let source = source.to_ascii_lowercase();
    let name = name.to_ascii_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|needle| name.contains(needle));

    if source.starts_with("c2pa") || has(&["digitalsourcetype", "c2pa", "jumbf", "contentcredential"]) {
        return Category::Ai;
    }
    if source == "png-text" && has(&["parameters", "prompt", "workflow", "negative"]) {
        return Category::Ai;
    }
    if source.starts_with("gps")
        || has(&["gps", "latitude", "longitude", "altitude", "location", "city", "country", "province", "sublocation", "geotag", "xyz"])
    {
        return Category::Location;
    }
    if has(&["thumbnail", "preview", "thumb"]) {
        return Category::Thumbnail;
    }
    if source.starts_with("icc") || has(&["icc", "colorprofile", "color profile"]) {
        return Category::ColorProfile;
    }
    if name == "orientation" {
        return Category::Orientation;
    }
    if has(&[
        "title",
        "subject",
        "description",
        "comment",
        "keyword",
        "caption",
        "headline",
        "label",
        "rating",
        "category",
        "lyrics",
        "album",
        "genre",
        "track",
        "composer",
    ]) {
        return Category::Description;
    }
    if has(&["attachment", "embedded", "javascript", "script", "coverart", "cover art", "picture", "apic", "chapter", "subtitle", "vba"]) {
        return Category::Embedded;
    }
    if has(&[
        "software",
        "producer",
        "creatortool",
        "application",
        "encoder",
        "encodedby",
        "encoded by",
        "tool",
        "appversion",
        "agent",
        "writingapp",
        "muxingapp",
        "generator",
        "template",
    ]) {
        return Category::Software;
    }
    if has(&[
        "artist",
        "author",
        "creator",
        "by-line",
        "byline",
        "copyright",
        "rights",
        "lastmodifiedby",
        "owner",
        "company",
        "manager",
        "writer",
        "credit",
        "publisher",
        "contact",
        "email",
        "person",
    ]) {
        return Category::Author;
    }
    if has(&["date", "timestamp", "created", "modified", "revision"]) || (name.ends_with("time") && !name.contains("exposure")) {
        return Category::Time;
    }
    if source.starts_with("makernote")
        || name == "make"
        || has(&[
            "model",
            "serial",
            "lens",
            "camera",
            "device",
            "hostcomputer",
            "body",
            "firmware",
            "exposure",
            "fnumber",
            "aperture",
            "iso",
            "focal",
            "flash",
            "whitebalance",
            "metering",
            "shutter",
        ])
    {
        return Category::Device;
    }
    Category::Other
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_fields_are_classified() {
        assert_eq!(classify("EXIF", "GPSLatitude"), Category::Location);
        assert_eq!(classify("EXIF", "Make"), Category::Device);
        assert_eq!(classify("EXIF", "ExposureTime"), Category::Device);
        assert_eq!(classify("EXIF", "DateTimeOriginal"), Category::Time);
        assert_eq!(classify("XMP-xmp", "CreatorTool"), Category::Software);
        assert_eq!(classify("XMP-dc", "creator"), Category::Author);
        assert_eq!(classify("XMP-Iptc4xmpExt", "DigitalSourceType"), Category::Ai);
        assert_eq!(classify("PNG-text", "parameters"), Category::Ai);
        assert_eq!(classify("EXIF", "Orientation"), Category::Orientation);
        assert_eq!(classify("PDF", "Title"), Category::Description);
    }

    #[test]
    fn script_inside_a_longer_word_is_not_embedded_content() {
        assert_eq!(classify("OOXML-core", "description"), Category::Description);
        assert_eq!(classify("OOXML-core", "descriptionText"), Category::Description);
        assert_eq!(classify("PDF", "JavaScript"), Category::Embedded);
        assert_eq!(classify("PDF", "OpenActionScript"), Category::Embedded);
        assert_eq!(classify("OOXML-core", "Company"), Category::Author);
    }
}
