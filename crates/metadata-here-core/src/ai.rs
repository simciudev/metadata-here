use serde::{Deserialize, Serialize};

use crate::{Category, Entry};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiVerdict {
    Generated,
    Edited,
    NotDeclared,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum C2paStatus {
    Absent,
    /// A Content Credentials manifest is embedded. Its signature is not validated.
    Present,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiSignal {
    pub kind: AiVerdict,
    pub source: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiAssessment {
    pub verdict: AiVerdict,
    pub c2pa: C2paStatus,
    pub signals: Vec<AiSignal>,
}

const GENERATOR_NAMES: [&str; 18] = [
    "midjourney",
    "dall-e",
    "dall·e",
    "stable diffusion",
    "stablediffusion",
    "firefly",
    "imagen",
    "novelai",
    "comfyui",
    "automatic1111",
    "invokeai",
    "leonardo.ai",
    "ideogram",
    "sora",
    "runway",
    "openai",
    "flux",
    "nano banana",
];
const EDITED_MARKERS: [&str; 3] = ["compositewithtrainedalgorithmicmedia", "algorithmicallyenhanced", "compositesynthetic"];
const GENERATED_MARKERS: [&str; 2] = ["trainedalgorithmicmedia", "algorithmicmedia"];

/// Derives what a file declares about AI involvement from its metadata.
///
/// This only reads what the file says about itself. It cannot tell whether an
/// unlabeled image was generated.
pub fn assess(entries: &[Entry]) -> AiAssessment {
    let mut signals = Vec::new();
    let mut c2pa = C2paStatus::Absent;

    for entry in entries {
        let value = entry.value.to_ascii_lowercase();
        let source = entry.key();
        if entry.source.to_ascii_lowercase().starts_with("c2pa") {
            c2pa = C2paStatus::Present;
        }
        let generation_prompt = entry.category == Category::Ai && entry.source.eq_ignore_ascii_case("png-text");
        let generator_tool =
            matches!(entry.category, Category::Software | Category::Ai) && GENERATOR_NAMES.iter().any(|n| value.contains(n));
        let kind = if EDITED_MARKERS.iter().any(|m| value.contains(m)) {
            Some(AiVerdict::Edited)
        } else if generation_prompt || generator_tool || GENERATED_MARKERS.iter().any(|m| value.contains(m)) {
            Some(AiVerdict::Generated)
        } else {
            None
        };
        if let Some(kind) = kind {
            signals.push(AiSignal { kind, source, detail: entry.value.clone() });
        }
    }

    let verdict = if signals.iter().any(|s| s.kind == AiVerdict::Generated) {
        AiVerdict::Generated
    } else if signals.iter().any(|s| s.kind == AiVerdict::Edited) {
        AiVerdict::Edited
    } else {
        AiVerdict::NotDeclared
    };
    AiAssessment { verdict, c2pa, signals }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_iptc_source_type_and_generators() {
        let entries = vec![
            Entry::new("XMP-Iptc4xmpExt", "DigitalSourceType", "http://cv.iptc.org/newscodes/digitalsourcetype/trainedAlgorithmicMedia"),
            Entry::new("EXIF", "Software", "Adobe Photoshop"),
        ];
        let result = assess(&entries);
        assert_eq!(result.verdict, AiVerdict::Generated);
        assert_eq!(result.signals.len(), 1);
    }

    #[test]
    fn composite_media_is_edited() {
        let entries = vec![Entry::new("C2PA", "Action", "compositeWithTrainedAlgorithmicMedia")];
        let result = assess(&entries);
        assert_eq!(result.verdict, AiVerdict::Edited);
        assert_eq!(result.c2pa, C2paStatus::Present);
    }

    #[test]
    fn plain_files_declare_nothing() {
        let result = assess(&[Entry::new("EXIF", "Make", "Canon")]);
        assert_eq!(result.verdict, AiVerdict::NotDeclared);
        assert_eq!(result.c2pa, C2paStatus::Absent);
    }
}
