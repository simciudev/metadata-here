use std::fmt;
use std::path::Path;

use memchr::memmem;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileFormat {
    Jpeg,
    Png,
    Webp,
    Gif,
    Tiff,
    Pdf,
    Docx,
    Xlsx,
    Pptx,
    Odt,
    Ods,
    Odp,
    Mp4,
    Mov,
    Mkv,
    Webm,
    Mp3,
    Flac,
    Ogg,
    Wav,
    M4a,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaKind {
    Image,
    Document,
    Video,
    Audio,
}

impl FileFormat {
    pub const ALL: [FileFormat; 21] = [
        FileFormat::Jpeg,
        FileFormat::Png,
        FileFormat::Webp,
        FileFormat::Gif,
        FileFormat::Tiff,
        FileFormat::Pdf,
        FileFormat::Docx,
        FileFormat::Xlsx,
        FileFormat::Pptx,
        FileFormat::Odt,
        FileFormat::Ods,
        FileFormat::Odp,
        FileFormat::Mp4,
        FileFormat::Mov,
        FileFormat::Mkv,
        FileFormat::Webm,
        FileFormat::Mp3,
        FileFormat::Flac,
        FileFormat::Ogg,
        FileFormat::Wav,
        FileFormat::M4a,
    ];

    pub fn name(self) -> &'static str {
        match self {
            FileFormat::Jpeg => "JPEG",
            FileFormat::Png => "PNG",
            FileFormat::Webp => "WebP",
            FileFormat::Gif => "GIF",
            FileFormat::Tiff => "TIFF",
            FileFormat::Pdf => "PDF",
            FileFormat::Docx => "DOCX",
            FileFormat::Xlsx => "XLSX",
            FileFormat::Pptx => "PPTX",
            FileFormat::Odt => "ODT",
            FileFormat::Ods => "ODS",
            FileFormat::Odp => "ODP",
            FileFormat::Mp4 => "MP4",
            FileFormat::Mov => "MOV",
            FileFormat::Mkv => "MKV",
            FileFormat::Webm => "WebM",
            FileFormat::Mp3 => "MP3",
            FileFormat::Flac => "FLAC",
            FileFormat::Ogg => "OGG",
            FileFormat::Wav => "WAV",
            FileFormat::M4a => "M4A",
        }
    }

    pub fn kind(self) -> MediaKind {
        match self {
            FileFormat::Jpeg | FileFormat::Png | FileFormat::Webp | FileFormat::Gif | FileFormat::Tiff => MediaKind::Image,
            FileFormat::Pdf
            | FileFormat::Docx
            | FileFormat::Xlsx
            | FileFormat::Pptx
            | FileFormat::Odt
            | FileFormat::Ods
            | FileFormat::Odp => MediaKind::Document,
            FileFormat::Mp4 | FileFormat::Mov | FileFormat::Mkv | FileFormat::Webm => MediaKind::Video,
            FileFormat::Mp3 | FileFormat::Flac | FileFormat::Ogg | FileFormat::Wav | FileFormat::M4a => MediaKind::Audio,
        }
    }

    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            FileFormat::Jpeg => &["jpg", "jpeg", "jpe", "jfif"],
            FileFormat::Png => &["png", "apng"],
            FileFormat::Webp => &["webp"],
            FileFormat::Gif => &["gif"],
            FileFormat::Tiff => &["tif", "tiff", "dng"],
            FileFormat::Pdf => &["pdf"],
            FileFormat::Docx => &["docx", "docm", "dotx"],
            FileFormat::Xlsx => &["xlsx", "xlsm", "xltx"],
            FileFormat::Pptx => &["pptx", "pptm", "potx"],
            FileFormat::Odt => &["odt", "ott"],
            FileFormat::Ods => &["ods", "ots"],
            FileFormat::Odp => &["odp", "otp"],
            FileFormat::Mp4 => &["mp4", "m4v"],
            FileFormat::Mov => &["mov", "qt"],
            FileFormat::Mkv => &["mkv", "mka", "mk3d"],
            FileFormat::Webm => &["webm"],
            FileFormat::Mp3 => &["mp3"],
            FileFormat::Flac => &["flac"],
            FileFormat::Ogg => &["ogg", "oga", "opus"],
            FileFormat::Wav => &["wav"],
            FileFormat::M4a => &["m4a", "m4b"],
        }
    }

    pub fn from_extension(path: &Path) -> Option<FileFormat> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        FileFormat::ALL.into_iter().find(|f| f.extensions().contains(&ext.as_str()))
    }

    /// Identifies a format from its leading bytes, never from the file name.
    pub fn sniff(bytes: &[u8]) -> Option<FileFormat> {
        let at = |offset: usize, magic: &[u8]| bytes.get(offset..offset + magic.len()) == Some(magic);

        if at(0, &[0xFF, 0xD8, 0xFF]) {
            return Some(FileFormat::Jpeg);
        }
        if at(0, b"\x89PNG\r\n\x1a\n") {
            return Some(FileFormat::Png);
        }
        if at(0, b"GIF87a") || at(0, b"GIF89a") {
            return Some(FileFormat::Gif);
        }
        if at(0, b"II*\0") || at(0, b"MM\0*") {
            return Some(FileFormat::Tiff);
        }
        if at(0, b"RIFF") {
            return match bytes.get(8..12) {
                Some(b"WEBP") => Some(FileFormat::Webp),
                Some(b"WAVE") => Some(FileFormat::Wav),
                _ => None,
            };
        }
        if memmem::find(&bytes[..bytes.len().min(1024)], b"%PDF-").is_some() {
            return Some(FileFormat::Pdf);
        }
        if at(0, b"fLaC") {
            return Some(FileFormat::Flac);
        }
        if at(0, b"OggS") {
            return Some(FileFormat::Ogg);
        }
        if at(0, b"ID3") || is_mpeg_audio_frame(bytes) {
            return Some(FileFormat::Mp3);
        }
        if at(4, b"ftyp") {
            return match bytes.get(8..12)? {
                b"qt  " => Some(FileFormat::Mov),
                b"M4A " | b"M4B " | b"M4P " => Some(FileFormat::M4a),
                b"heic" | b"heix" | b"heim" | b"heis" | b"hevc" | b"mif1" | b"msf1" | b"avif" | b"crx " => None,
                _ => Some(FileFormat::Mp4),
            };
        }
        if [b"moov", b"mdat", b"wide", b"free", b"skip", b"pnot"].iter().any(|atom| at(4, *atom)) {
            return Some(FileFormat::Mov);
        }
        if at(0, &[0x1A, 0x45, 0xDF, 0xA3]) {
            let header = &bytes[..bytes.len().min(64)];
            return Some(if memmem::find(header, b"webm").is_some() { FileFormat::Webm } else { FileFormat::Mkv });
        }
        if at(0, b"PK\x03\x04") {
            // OpenDocument packages start with a stored `mimetype` entry naming the kind.
            if at(30, b"mimetype") {
                let kinds: [(&[u8], FileFormat); 3] = [
                    (b"application/vnd.oasis.opendocument.text", FileFormat::Odt),
                    (b"application/vnd.oasis.opendocument.spreadsheet", FileFormat::Ods),
                    (b"application/vnd.oasis.opendocument.presentation", FileFormat::Odp),
                ];
                if let Some((_, format)) = kinds.into_iter().find(|(mime, _)| at(38, mime)) {
                    return Some(format);
                }
            }
            return [
                (&b"word/document"[..], FileFormat::Docx),
                (&b"xl/workbook"[..], FileFormat::Xlsx),
                (&b"ppt/presentation"[..], FileFormat::Pptx),
            ]
            .into_iter()
            .find(|(marker, _)| memmem::find(bytes, marker).is_some())
            .map(|(_, format)| format);
        }
        None
    }
}

fn is_mpeg_audio_frame(bytes: &[u8]) -> bool {
    matches!(bytes, [0xFF, second, ..] if second & 0xE0 == 0xE0 && second & 0x06 != 0)
}

impl fmt::Display for FileFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffs_magic_bytes() {
        assert_eq!(FileFormat::sniff(&[0xFF, 0xD8, 0xFF, 0xE0]), Some(FileFormat::Jpeg));
        assert_eq!(FileFormat::sniff(b"RIFF\0\0\0\0WEBPVP8 "), Some(FileFormat::Webp));
        assert_eq!(FileFormat::sniff(b"RIFF\0\0\0\0WAVEfmt "), Some(FileFormat::Wav));
        assert_eq!(FileFormat::sniff(b"\0\0\0\x18ftypqt  \0\0"), Some(FileFormat::Mov));
        assert_eq!(FileFormat::sniff(b"\0\0\0\x18ftypM4A \0\0"), Some(FileFormat::M4a));
        assert_eq!(FileFormat::sniff(b"\0\0\0\x18ftypisom\0\0"), Some(FileFormat::Mp4));
        assert_eq!(FileFormat::sniff(b"\0\0\0\x18ftypheic\0\0"), None);
        assert_eq!(FileFormat::sniff(b"%PDF-1.7\n"), Some(FileFormat::Pdf));
        assert_eq!(FileFormat::sniff(b"PK\x03\x04....word/document.xml"), Some(FileFormat::Docx));
        // A zip local header (30 bytes) whose first entry is the stored `mimetype`.
        let odf = |mime: &str| {
            let mut bytes = b"PK\x03\x04".to_vec();
            bytes.resize(30, 0);
            bytes.extend_from_slice(b"mimetype");
            bytes.extend_from_slice(mime.as_bytes());
            bytes
        };
        assert_eq!(FileFormat::sniff(&odf("application/vnd.oasis.opendocument.text")), Some(FileFormat::Odt));
        assert_eq!(FileFormat::sniff(&odf("application/vnd.oasis.opendocument.spreadsheet")), Some(FileFormat::Ods));
        assert_eq!(FileFormat::sniff(&odf("application/vnd.oasis.opendocument.presentation")), Some(FileFormat::Odp));
        assert_eq!(FileFormat::sniff(b"hello"), None);
    }

    #[test]
    fn maps_extensions() {
        assert_eq!(FileFormat::from_extension(Path::new("a/B.JPG")), Some(FileFormat::Jpeg));
        assert_eq!(FileFormat::from_extension(Path::new("song.opus")), Some(FileFormat::Ogg));
        assert_eq!(FileFormat::from_extension(Path::new("report.ODT")), Some(FileFormat::Odt));
        assert_eq!(FileFormat::from_extension(Path::new("notes.txt")), None);
    }
}
