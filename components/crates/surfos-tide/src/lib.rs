// SPDX-License-Identifier: Apache-2.0
//! Tide accepts an update only when a trusted key signs the manifest and the
//! image reference stays on the configured channel. A failed health check
//! plans a rollback. Developer overlay is refused unless the image itself
//! was built with the developer marker.

#![forbid(unsafe_code)]

use serde::Deserialize;
use surfos_common::attest::{self, AttestError};
use surfos_common::{parse_version, Version};
use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum TideError {
    #[error("update signature was rejected")]
    Signature,
    #[error("update manifest is not valid: {0}")]
    Manifest(&'static str),
    #[error("update URL is not allowed")]
    Url,
    #[error("staged image does not match the signed digest")]
    Digest,
    #[error("developer overlay is not available on this image")]
    Overlay,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Channel {
    pub manifest_url: String,
    pub allowed_image_prefix: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Manifest {
    pub product: String,
    pub version: String,
    pub image: String,
    pub digest: String,
    pub rollback: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    UpToDate,
    Upgrade {
        version: String,
        image: String,
        digest: String,
    },
    Rollback {
        reason: String,
    },
}

pub fn load_channel(text: &str) -> Result<Channel, TideError> {
    let channel: Channel = toml::from_str(text).map_err(|_| TideError::Manifest("channel"))?;
    validate_manifest_url(&channel.manifest_url)?;
    if channel.allowed_image_prefix.is_empty() || channel.allowed_image_prefix.contains(' ') {
        return Err(TideError::Manifest("prefix"));
    }
    Ok(channel)
}

pub fn validate_manifest_url(url: &str) -> Result<(), TideError> {
    let Some(rest) = url.strip_prefix("https://") else {
        return Err(TideError::Url);
    };
    if rest.is_empty() || rest.contains('@') || rest.contains(' ') || rest.contains('\\') {
        return Err(TideError::Url);
    }
    let host = rest.split('/').next().unwrap_or("");
    let host = host.split(':').next().unwrap_or("");
    if host.is_empty()
        || host.eq_ignore_ascii_case("localhost")
        || host == "127.0.0.1"
        || host == "::1"
    {
        return Err(TideError::Url);
    }
    Ok(())
}

pub fn verify_manifest(
    bytes: &[u8],
    signature_hex: &str,
    public_keys: &[[u8; 32]],
) -> Result<Manifest, TideError> {
    let signature: [u8; 64] = attest::parse_hex_fixed(signature_hex).map_err(map_attest)?;
    let ok = public_keys
        .iter()
        .any(|key| attest::verify(key, bytes, &signature).is_ok());
    if !ok {
        return Err(TideError::Signature);
    }
    let manifest: Manifest =
        serde_json::from_slice(bytes).map_err(|_| TideError::Manifest("json"))?;
    if manifest.product != "surfos" || manifest.rollback != "automatic" {
        return Err(TideError::Manifest("product"));
    }
    parse_version(&manifest.version).map_err(|_| TideError::Manifest("version"))?;
    if !digest_ok(&manifest.digest) {
        return Err(TideError::Manifest("digest"));
    }
    Ok(manifest)
}

fn digest_ok(digest: &str) -> bool {
    let Some(hex_part) = digest.strip_prefix("sha256:") else {
        return false;
    };
    hex_part.len() == 64 && hex_part.chars().all(|ch| ch.is_ascii_hexdigit())
}

fn map_attest(_: AttestError) -> TideError {
    TideError::Signature
}

pub fn image_allowed(prefix: &str, image: &str) -> bool {
    if image == prefix {
        return true;
    }
    image.starts_with(prefix)
        && image
            .as_bytes()
            .get(prefix.len())
            .is_some_and(|b| *b == b':' || *b == b'@')
}

pub fn plan_upgrade(
    channel: &Channel,
    manifest: &Manifest,
    current: &Version,
) -> Result<Plan, TideError> {
    if !image_allowed(&channel.allowed_image_prefix, &manifest.image) {
        return Err(TideError::Manifest("image"));
    }
    let next = parse_version(&manifest.version).map_err(|_| TideError::Manifest("version"))?;
    if next > *current {
        Ok(Plan::Upgrade {
            version: manifest.version.clone(),
            image: manifest.image.clone(),
            digest: manifest.digest.clone(),
        })
    } else {
        Ok(Plan::UpToDate)
    }
}

pub fn plan_health(healthy: bool) -> Plan {
    if healthy {
        Plan::UpToDate
    } else {
        Plan::Rollback {
            reason: "boot health checks failed".into(),
        }
    }
}

pub fn accept_staged_digest(expected: &str, staged: &str) -> Result<(), TideError> {
    if expected == staged && digest_ok(expected) {
        Ok(())
    } else {
        Err(TideError::Digest)
    }
}

pub fn bootc_argv(plan: &Plan) -> Option<Vec<String>> {
    match plan {
        Plan::Upgrade { .. } => Some(vec!["bootc".into(), "upgrade".into(), "--quiet".into()]),
        Plan::Rollback { .. } => Some(vec!["bootc".into(), "rollback".into()]),
        Plan::UpToDate => None,
    }
}

pub fn curl_argv(url: &str, dest: &str) -> Result<Vec<String>, TideError> {
    validate_manifest_url(url)?;
    if dest.contains('\n') || dest.starts_with('-') {
        return Err(TideError::Url);
    }
    Ok(vec![
        "curl".into(),
        "--fail".into(),
        "--silent".into(),
        "--show-error".into(),
        "--proto".into(),
        "=https".into(),
        "--tlsv1.2".into(),
        "--max-time".into(),
        "60".into(),
        "--output".into(),
        dest.into(),
        url.into(),
    ])
}

pub fn overlay_allowed(marker_exists: bool) -> Result<(), TideError> {
    if marker_exists {
        Ok(())
    } else {
        Err(TideError::Overlay)
    }
}

pub fn overlay_argv() -> Vec<String> {
    vec!["bootc".into(), "usroverlay".into()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use surfos_common::attest::{self, TEST_SEED};

    fn channel() -> Channel {
        Channel {
            manifest_url: "https://updates.example.invalid/surfos/manifest.json".into(),
            allowed_image_prefix: surfos_common::IMAGE_REF.into(),
        }
    }

    fn signed(body: &str) -> (Vec<u8>, String, [u8; 32]) {
        let bytes = body.as_bytes().to_vec();
        let sig = attest::sign(&TEST_SEED, &bytes).unwrap();
        (
            bytes,
            hex::encode(sig),
            attest::public_from_secret(&TEST_SEED),
        )
    }

    #[test]
    fn accepts_a_newer_signed_image_and_rejects_a_swap() {
        let body = r#"{
            "product":"surfos",
            "version":"0.2.0",
            "image":"ghcr.io/spacemoney-io/surfos:0.2.0",
            "digest":"sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "rollback":"automatic"
        }"#;
        let (bytes, sig, public) = signed(body);
        let manifest = verify_manifest(&bytes, &sig, &[public]).unwrap();
        let plan = plan_upgrade(&channel(), &manifest, &parse_version("0.1.0").unwrap()).unwrap();
        assert!(matches!(plan, Plan::Upgrade { .. }));
        let argv = bootc_argv(&plan).unwrap();
        assert_eq!(argv, vec!["bootc", "upgrade", "--quiet"]);
        assert!(verify_manifest(b"{}\n", &sig, &[public]).is_err());
    }

    #[test]
    fn rejects_other_registries_unsigned_payloads_and_local_urls() {
        let body = r#"{
            "product":"surfos",
            "version":"0.2.0",
            "image":"ghcr.io/spacemoney-io/surfos.evil:0.2.0",
            "digest":"sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "rollback":"automatic"
        }"#;
        let (bytes, sig, public) = signed(body);
        let manifest = verify_manifest(&bytes, &sig, &[public]).unwrap();
        assert!(plan_upgrade(&channel(), &manifest, &parse_version("0.1.0").unwrap()).is_err());
        assert!(validate_manifest_url("http://updates.example.invalid/a").is_err());
        assert!(validate_manifest_url("https://user:pass@updates.example.invalid/a").is_err());
        assert!(validate_manifest_url("https://127.0.0.1/manifest.json").is_err());
        assert!(
            validate_manifest_url("https://updates.example.invalid/surfos/manifest.json").is_ok()
        );
    }

    #[test]
    fn health_failure_rolls_back_and_digest_must_match() {
        assert!(matches!(plan_health(false), Plan::Rollback { .. }));
        assert!(accept_staged_digest(
            "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
        )
        .is_err());
        assert!(overlay_allowed(false).is_err());
        assert!(overlay_allowed(true).is_ok());
        assert_eq!(overlay_argv(), vec!["bootc", "usroverlay"]);
    }

    #[test]
    fn the_shipped_channel_is_this_repository() {
        let text = include_str!("../../../../os/usr/share/surfos/channel.toml");
        let channel = load_channel(text).unwrap();
        assert_eq!(channel.allowed_image_prefix, surfos_common::IMAGE_REF);
        assert!(image_allowed(
            surfos_common::IMAGE_REF,
            &format!("{}:0.1.0", surfos_common::IMAGE_REF)
        ));
        assert!(!image_allowed(
            surfos_common::IMAGE_REF,
            "quay.io/surfos/desktop:0.1.0"
        ));
    }

    #[test]
    fn curl_stays_on_https() {
        let argv = curl_argv(
            "https://updates.example.invalid/surfos/manifest.json",
            "/var/lib/surfos/tide/manifest.json",
        )
        .unwrap();
        assert!(argv.iter().any(|arg| arg == "--proto"));
        assert!(argv.iter().any(|arg| arg == "=https"));
        assert!(curl_argv("file:///etc/passwd", "/tmp/x").is_err());
    }
}
