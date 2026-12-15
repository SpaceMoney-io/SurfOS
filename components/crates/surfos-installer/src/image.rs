// SPDX-License-Identifier: Apache-2.0
//! Image manifest verification. The signature covers the published hash.
//! The bytes on disk must hash to that value. Production keys stay outside
//! this repository.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use surfos_common::attest;

use crate::InstallError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageManifest {
    pub product: String,
    pub version: String,
    pub url: String,
    /// Container image the release publishes. The signature covers this.
    pub image: String,
    pub sha256: String,
    pub size: u64,
    #[serde(default)]
    pub signature: String,
}

pub fn manifest_message(manifest: &ImageManifest) -> Vec<u8> {
    format!(
        "surfos-image-v2\n{}\n{}\n{}\n{}\n{}\n{}\n",
        manifest.product.trim(),
        manifest.version.trim(),
        manifest.url.trim(),
        manifest.image.trim(),
        manifest.sha256.trim().to_ascii_lowercase(),
        manifest.size
    )
    .into_bytes()
}

pub fn require_https(url: &str) -> Result<(), InstallError> {
    let lower = url.trim().to_ascii_lowercase();
    if lower.starts_with("https://") && !lower.contains(' ') {
        Ok(())
    } else {
        Err(InstallError::Url)
    }
}

pub fn sign_manifest(secret: &[u8; 32], manifest: &ImageManifest) -> Result<String, InstallError> {
    let signature =
        attest::sign(secret, &manifest_message(manifest)).map_err(|_| InstallError::Signature)?;
    Ok(hex::encode(signature))
}

pub fn verify_manifest(manifest: &ImageManifest, public: &[u8; 32]) -> Result<(), InstallError> {
    require_https(&manifest.url)?;
    if manifest.product.trim() != "SurfOS" {
        return Err(InstallError::Signature);
    }
    if manifest.image.trim() != surfos_common::IMAGE_REF
        && !manifest
            .image
            .trim()
            .starts_with(&format!("{}:", surfos_common::IMAGE_REF))
        && !manifest
            .image
            .trim()
            .starts_with(&format!("{}@", surfos_common::IMAGE_REF))
    {
        return Err(InstallError::Signature);
    }
    if manifest.sha256.trim().len() != 64
        || !manifest.sha256.chars().all(|ch| ch.is_ascii_hexdigit())
    {
        return Err(InstallError::HashMismatch);
    }
    let signature = hex::decode(manifest.signature.trim()).map_err(|_| InstallError::Signature)?;
    let signature: [u8; 64] = signature.try_into().map_err(|_| InstallError::Signature)?;
    attest::verify(public, &manifest_message(manifest), &signature)
        .map_err(|_| InstallError::Signature)
}

pub fn hash_file(path: &Path) -> Result<String, InstallError> {
    let mut file = File::open(path).map_err(|_| InstallError::Io)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buf).map_err(|_| InstallError::Io)?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }
    Ok(hex::encode(hasher.finalize()))
}

pub fn verify_paths(
    manifest_path: &Path,
    image: &Path,
    key_path: &Path,
) -> Result<(), InstallError> {
    let bytes = std::fs::read(manifest_path).map_err(|_| InstallError::Io)?;
    let manifest: ImageManifest =
        serde_json::from_slice(&bytes).map_err(|_| InstallError::Signature)?;
    let text = std::fs::read_to_string(key_path).map_err(|_| InstallError::Io)?;
    let public = attest::parse_hex_fixed(text.trim()).map_err(|_| InstallError::Signature)?;
    verify_file(image, &manifest, &public)
}

pub fn verify_file(
    path: &Path,
    manifest: &ImageManifest,
    public: &[u8; 32],
) -> Result<(), InstallError> {
    verify_manifest(manifest, public)?;
    let got = hash_file(path)?;
    if got.eq_ignore_ascii_case(manifest.sha256.trim()) {
        let meta = std::fs::metadata(path).map_err(|_| InstallError::Io)?;
        if manifest.size != 0 && meta.len() != manifest.size {
            return Err(InstallError::HashMismatch);
        }
        Ok(())
    } else {
        Err(InstallError::HashMismatch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use surfos_common::attest::{public_from_secret, TEST_SEED};

    fn signed(bytes: &[u8]) -> (ImageManifest, [u8; 32]) {
        let public = public_from_secret(&TEST_SEED);
        let mut manifest = ImageManifest {
            product: "SurfOS".into(),
            version: "0.1.0".into(),
            url: "https://github.com/SpaceMoney-io/SurfOS/releases/download/v0.1.0/surfos.iso"
                .into(),
            image: format!("{}:0.1.0", surfos_common::IMAGE_REF),
            sha256: hex::encode(sha2::Sha256::digest(bytes)),
            size: bytes.len() as u64,
            signature: String::new(),
        };
        manifest.signature = sign_manifest(&TEST_SEED, &manifest).unwrap();
        (manifest, public)
    }

    #[test]
    fn signature_and_hash_must_both_match() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("surfos.iso");
        std::fs::write(&path, b"surfos-image-bytes").unwrap();
        let (manifest, public) = signed(b"surfos-image-bytes");
        assert!(verify_file(&path, &manifest, &public).is_ok());
        std::fs::write(&path, b"tampered-image-bytes").unwrap();
        assert_eq!(
            verify_file(&path, &manifest, &public),
            Err(InstallError::HashMismatch)
        );
        let mut bad = signed(b"surfos-image-bytes").0;
        bad.signature.replace_range(0..2, "00");
        assert_eq!(verify_manifest(&bad, &public), Err(InstallError::Signature));
        let mut swapped = signed(b"surfos-image-bytes").0;
        swapped.image = "quay.io/surfos/desktop:0.1.0".into();
        assert_eq!(
            verify_manifest(&swapped, &public),
            Err(InstallError::Signature)
        );
    }

    #[test]
    fn plain_http_is_refused() {
        assert_eq!(
            require_https("http://downloads.example.invalid/surfos.iso"),
            Err(InstallError::Url)
        );
        assert_eq!(
            require_https("file:///tmp/surfos.iso"),
            Err(InstallError::Url)
        );
        assert!(require_https("https://downloads.example.invalid/surfos.iso").is_ok());
    }
}
