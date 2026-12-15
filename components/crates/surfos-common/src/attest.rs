// SPDX-License-Identifier: Apache-2.0

use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum AttestError {
    #[error("key material has the wrong length")]
    Length,
    #[error("key is not a valid ed25519 key")]
    Key,
    #[error("signature is not valid")]
    Signature,
    #[error("refusing an all-zero signing seed")]
    ZeroSeed,
}

pub fn sign(secret: &[u8; 32], message: &[u8]) -> Result<[u8; 64], AttestError> {
    if secret.iter().all(|b| *b == 0) {
        return Err(AttestError::ZeroSeed);
    }
    let key = SigningKey::from_bytes(secret);
    let signature = key.sign(message);
    Ok(signature.to_bytes())
}

pub fn verify(public: &[u8; 32], message: &[u8], signature: &[u8; 64]) -> Result<(), AttestError> {
    let key = VerifyingKey::from_bytes(public).map_err(|_| AttestError::Key)?;
    let signature = Signature::from_bytes(signature);
    key.verify(message, &signature)
        .map_err(|_| AttestError::Signature)
}

pub fn public_from_secret(secret: &[u8; 32]) -> [u8; 32] {
    SigningKey::from_bytes(secret).verifying_key().to_bytes()
}

pub fn parse_hex_fixed<const N: usize>(text: &str) -> Result<[u8; N], AttestError> {
    let cleaned = text.trim();
    let bytes = hex::decode(cleaned).map_err(|_| AttestError::Length)?;
    bytes.try_into().map_err(|_| AttestError::Length)
}

/// Test-only seed. It is public on purpose and must never be used as a
/// production update or catalog key.
pub const TEST_SEED: [u8; 32] = *b"surfos-test-seed-do-not-ship!!!!";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_tamper() {
        let public = public_from_secret(&TEST_SEED);
        let message = b"catalog-bytes";
        let signature = sign(&TEST_SEED, message).unwrap();
        assert!(verify(&public, message, &signature).is_ok());
        let mut tampered = message.to_vec();
        tampered[0] ^= 0xff;
        assert_eq!(
            verify(&public, &tampered, &signature),
            Err(AttestError::Signature)
        );
    }

    #[test]
    fn zero_seed_is_refused() {
        assert_eq!(sign(&[0; 32], b"x"), Err(AttestError::ZeroSeed));
    }

    #[test]
    fn test_seed_is_32_bytes_and_not_zero() {
        assert_eq!(TEST_SEED.len(), 32);
        assert!(TEST_SEED.iter().any(|b| *b != 0));
    }
}
