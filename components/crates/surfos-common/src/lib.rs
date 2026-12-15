// SPDX-License-Identifier: Apache-2.0
//! Shared primitives for SurfOS components.
//!
//! Production signing keys are never stored in this crate. Tests use a
//! public, non-secret seed that cannot authorize a real update channel.

#![forbid(unsafe_code)]

pub mod attest;
pub mod confine;

use thiserror::Error;

pub const PRODUCT: &str = "SurfOS";
pub const VERSION: &str = "0.1.0";

/// Container image published by this repository. The namespace is the
/// GitHub org that owns the repo, so an outsider cannot register it.
pub const IMAGE_REF: &str = "ghcr.io/spacemoney-io/surfos";

pub const STYLES: &[&str] = &["crest", "drift", "keel", "lumen", "nightwave"];

/// Settings a running system is not allowed to change.
/// Developer mode is also locked: it exists only on an image that was
/// re-provisioned with the marker file, never as a preference.
pub const LOCKED_KEYS: &[&str] = &[
    "security.selinux",
    "security.secure_boot",
    "security.measured_boot",
    "security.disk_encryption",
    "security.firewall",
    "security.immutable_root",
    "security.sandbox",
    "security.telemetry",
    "security.lockdown",
    "security.usbguard",
    "security.automatic_updates",
    "security.root_login",
    "security.developer_mode",
    "security.scanner",
];

pub fn known_style(id: &str) -> bool {
    STYLES.contains(&id)
}

pub fn is_locked_key(key: &str) -> bool {
    key.starts_with("security.") || LOCKED_KEYS.contains(&key)
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum VersionError {
    #[error("version must be major.minor.patch")]
    Invalid,
}

pub fn parse_version(text: &str) -> Result<Version, VersionError> {
    let mut parts = text.split('.');
    let major = parts
        .next()
        .ok_or(VersionError::Invalid)?
        .parse()
        .map_err(|_| VersionError::Invalid)?;
    let minor = parts
        .next()
        .ok_or(VersionError::Invalid)?
        .parse()
        .map_err(|_| VersionError::Invalid)?;
    let patch = parts
        .next()
        .ok_or(VersionError::Invalid)?
        .parse()
        .map_err(|_| VersionError::Invalid)?;
    if parts.next().is_some() || text.is_empty() {
        return Err(VersionError::Invalid);
    }
    Ok(Version {
        major,
        minor,
        patch,
    })
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(bytes);
    hex::encode(digest)
}

pub fn sanitize_filename(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars().take(80) {
        if ch.is_ascii_alphanumeric() || ch == '.' || ch == '-' || ch == '_' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() || out == "." || out == ".." {
        "file".to_string()
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_and_locks_are_stable() {
        assert!(known_style("crest"));
        assert!(known_style("lumen"));
        assert!(known_style("nightwave"));
        assert!(!known_style("luna"));
        assert!(is_locked_key("security.firewall"));
        assert!(is_locked_key("security.anything_new"));
        assert!(!is_locked_key("desktop.style"));
    }

    #[test]
    fn versions_compare_and_reject_junk() {
        let older = parse_version("0.1.0").unwrap();
        let newer = parse_version("0.2.0").unwrap();
        assert!(newer > older);
        assert!(parse_version("1.0").is_err());
        assert!(parse_version("1.0.0-rc1").is_err());
        assert!(parse_version("01.2.3").is_ok());
    }

    #[test]
    fn filename_sanitizer_drops_path_pieces() {
        assert_eq!(sanitize_filename("../etc/passwd"), ".._etc_passwd");
        assert_eq!(sanitize_filename(".."), "file");
        assert_eq!(
            sanitize_filename("quarterly report.docx"),
            "quarterly_report.docx"
        );
    }
}
