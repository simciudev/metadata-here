use std::fs;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use chrono::{DateTime, Utc};
use directories::ProjectDirs;
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{AiAssessment, Entry, Error, FileFormat, Result};

pub const SIGNATURE_ALGORITHM: &str = "Ed25519";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// A second read found no removable metadata left.
    Passed,
    /// The cleaned copy is smaller in metadata but some fields remain.
    Partial,
}

/// A file identified by name and content hash. Full paths stay out of reports
/// so a shared report does not reveal the local folder layout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDigest {
    pub name: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verification {
    /// The independent readers that re-read the cleaned copy.
    pub readers: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportSignature {
    pub algorithm: String,
    pub public_key: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CleanReport {
    pub id: Uuid,
    pub created_at: DateTime<Utc>,
    pub engine_version: String,
    pub format: FileFormat,
    pub status: Status,
    pub input: FileDigest,
    pub output: FileDigest,
    pub removed: Vec<Entry>,
    pub remaining: Vec<Entry>,
    pub kept: Vec<Entry>,
    pub ai: AiAssessment,
    pub verification: Verification,
    pub notes: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<ReportSignature>,
}

impl CleanReport {
    fn signed_payload(&self) -> Vec<u8> {
        let unsigned = CleanReport { signature: None, ..self.clone() };
        serde_json::to_vec(&unsigned).expect("reports always serialize")
    }

    /// Returns true when the report carries a valid signature over every field.
    pub fn verify_signature(&self) -> Result<bool> {
        let Some(signature) = &self.signature else { return Ok(false) };
        if signature.algorithm != SIGNATURE_ALGORITHM {
            return Ok(false);
        }
        let key_bytes: [u8; 32] =
            decode(&signature.public_key)?.try_into().map_err(|_| Error::Signing("public key must be 32 bytes".into()))?;
        let key = VerifyingKey::from_bytes(&key_bytes).map_err(|e| Error::Signing(e.to_string()))?;
        let value = Signature::from_slice(&decode(&signature.value)?).map_err(|e| Error::Signing(e.to_string()))?;
        Ok(key.verify(&self.signed_payload(), &value).is_ok())
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("reports always serialize")
    }
}

fn decode(value: &str) -> Result<Vec<u8>> {
    BASE64.decode(value).map_err(|e| Error::Signing(e.to_string()))
}

/// Signs reports with a key that is created on first use and never leaves the device.
pub struct ReportSigner {
    key: SigningKey,
}

impl ReportSigner {
    pub fn from_seed(seed: [u8; 32]) -> Self {
        Self { key: SigningKey::from_bytes(&seed) }
    }

    pub fn generate() -> Result<Self> {
        let mut seed = [0u8; 32];
        getrandom::fill(&mut seed).map_err(|e| Error::Signing(e.to_string()))?;
        Ok(Self::from_seed(seed))
    }

    pub fn default_key_path() -> Option<PathBuf> {
        ProjectDirs::from("here", "metadata", "metadata.here").map(|dirs| dirs.data_dir().join("report-signing.key"))
    }

    pub fn load_or_create(path: &Path) -> Result<Self> {
        if path.exists() {
            let seed: [u8; 32] = hex::decode(fs::read_to_string(path)?.trim())
                .ok()
                .and_then(|bytes| bytes.try_into().ok())
                .ok_or_else(|| Error::Signing(format!("{} is not a valid signing key", path.display())))?;
            return Ok(Self::from_seed(seed));
        }
        let signer = Self::generate()?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(path, hex::encode(signer.key.to_bytes()))?;
        restrict_permissions(path)?;
        Ok(signer)
    }

    pub fn public_key(&self) -> String {
        BASE64.encode(self.key.verifying_key().to_bytes())
    }

    pub fn sign(&self, report: &mut CleanReport) {
        let signature = self.key.sign(&report.signed_payload());
        report.signature = Some(ReportSignature {
            algorithm: SIGNATURE_ALGORITHM.into(),
            public_key: self.public_key(),
            value: BASE64.encode(signature.to_bytes()),
        });
    }
}

#[cfg(unix)]
fn restrict_permissions(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    Ok(())
}

#[cfg(not(unix))]
fn restrict_permissions(_path: &Path) -> Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AiVerdict, C2paStatus};

    fn report() -> CleanReport {
        let digest = FileDigest { name: "a.jpg".into(), size: 1, sha256: "00".into() };
        CleanReport {
            id: Uuid::nil(),
            created_at: DateTime::<Utc>::UNIX_EPOCH,
            engine_version: "test".into(),
            format: FileFormat::Jpeg,
            status: Status::Passed,
            input: digest.clone(),
            output: digest,
            removed: vec![Entry::new("EXIF", "GPSLatitude", "52")],
            remaining: vec![],
            kept: vec![],
            ai: AiAssessment { verdict: AiVerdict::NotDeclared, c2pa: C2paStatus::Absent, signals: vec![] },
            verification: Verification { readers: vec!["metadata/jpeg".into()] },
            notes: vec![],
            signature: None,
        }
    }

    #[test]
    fn signature_round_trips_and_detects_tampering() {
        let signer = ReportSigner::from_seed([7; 32]);
        let mut report = report();
        signer.sign(&mut report);
        let parsed: CleanReport = serde_json::from_str(&report.to_json()).unwrap();
        assert!(parsed.verify_signature().unwrap());

        let mut tampered = parsed;
        tampered.removed.clear();
        assert!(!tampered.verify_signature().unwrap());
    }

    #[test]
    fn key_is_persisted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/key");
        let first = ReportSigner::load_or_create(&path).unwrap().public_key();
        let second = ReportSigner::load_or_create(&path).unwrap().public_key();
        assert_eq!(first, second);
    }
}
