//! Release signature check for the claw-server binary Juno ships.
//!
//! The packaging script (`scripts/build/handsoff-package.ts`) signs the exact bytes of the
//! server executable with Juno's Ed25519 release key and writes the 64-byte signature as hex
//! beside it (`<exe>.sig`). The launcher is compiled with the matching public key and refuses
//! to start a server that fails this check, so a swapped binary (an upstream OTA, a stray
//! copy, tampering) never runs in Juno's place. The private key never enters the repository.

use std::path::{Path, PathBuf};

use anyhow::{Context, anyhow, bail};
use ed25519_dalek::{Signature, VerifyingKey};

/// The release public key as 64 hex characters, baked in by the packaging script.
/// A plain `cargo build` has none, and such a launcher refuses to start any server.
pub const BAKED_PUBLIC_KEY: Option<&str> = option_env!("HANDSOFF_RELEASE_PUBKEY");

/// Path of the detached signature for `binary`: the same name with `.sig` appended.
#[must_use]
pub fn signature_path(binary: &Path) -> PathBuf {
    let mut name = binary.as_os_str().to_os_string();
    name.push(".sig");
    PathBuf::from(name)
}

/// Parses the baked public key. Fails for an unsigned development build.
pub fn release_key() -> anyhow::Result<VerifyingKey> {
    let hex = BAKED_PUBLIC_KEY.ok_or_else(|| {
        anyhow!("this Juno launcher was built without a release key, so it cannot trust any server")
    })?;
    parse_public_key(hex)
}

/// Parses a 32-byte Ed25519 public key written as hex.
pub fn parse_public_key(hex: &str) -> anyhow::Result<VerifyingKey> {
    let bytes: [u8; 32] = decode_hex(hex.trim())?
        .try_into()
        .map_err(|_| anyhow!("release public key must be 32 bytes"))?;
    VerifyingKey::from_bytes(&bytes).context("release public key is not a valid Ed25519 key")
}

/// Checks `binary` against its `.sig` file with `key`. Strict verification rejects
/// malleable or small-order signatures that plain verification would accept.
pub fn verify_file(binary: &Path, key: &VerifyingKey) -> anyhow::Result<()> {
    let contents =
        std::fs::read(binary).with_context(|| format!("cannot read {}", binary.display()))?;
    let sig_path = signature_path(binary);
    let sig_hex = std::fs::read_to_string(&sig_path)
        .with_context(|| format!("signature file missing: {}", sig_path.display()))?;
    let sig_bytes: [u8; 64] = decode_hex(sig_hex.trim())?
        .try_into()
        .map_err(|_| anyhow!("signature must be 64 bytes"))?;
    let signature = Signature::from_bytes(&sig_bytes);
    key.verify_strict(&contents, &signature)
        .map_err(|_| anyhow!("{} is not signed by Juno's release key", binary.display()))
}

fn decode_hex(text: &str) -> anyhow::Result<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        bail!("hex text has an odd length");
    }
    (0..text.len())
        .step_by(2)
        .map(|i| {
            text.get(i..i + 2)
                .and_then(|pair| u8::from_str_radix(pair, 16).ok())
                .ok_or_else(|| anyhow!("invalid hex at position {i}"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn signed_binary(dir: &Path, key: &SigningKey, contents: &[u8]) -> anyhow::Result<PathBuf> {
        let binary = dir.join("server.exe");
        std::fs::write(&binary, contents)?;
        let sig = key.sign(contents);
        std::fs::write(signature_path(&binary), hex(&sig.to_bytes()))?;
        Ok(binary)
    }

    #[test]
    fn accepts_a_binary_signed_by_the_release_key() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let key = SigningKey::from_bytes(&[7; 32]);
        let binary = signed_binary(dir.path(), &key, b"juno server")?;
        let public = parse_public_key(&hex(key.verifying_key().as_bytes()))?;
        verify_file(&binary, &public)
    }

    #[test]
    fn rejects_a_binary_changed_after_signing() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let key = SigningKey::from_bytes(&[7; 32]);
        let binary = signed_binary(dir.path(), &key, b"juno server")?;
        std::fs::write(&binary, b"upstream server")?;
        assert!(verify_file(&binary, &key.verifying_key()).is_err());
        Ok(())
    }

    #[test]
    fn rejects_a_binary_signed_by_another_key() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let binary = signed_binary(
            dir.path(),
            &SigningKey::from_bytes(&[9; 32]),
            b"juno server",
        )?;
        let release = SigningKey::from_bytes(&[7; 32]).verifying_key();
        assert!(verify_file(&binary, &release).is_err());
        Ok(())
    }

    #[test]
    fn rejects_a_binary_without_a_signature_file() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let binary = dir.path().join("server.exe");
        std::fs::write(&binary, b"juno server")?;
        let release = SigningKey::from_bytes(&[7; 32]).verifying_key();
        assert!(verify_file(&binary, &release).is_err());
        Ok(())
    }

    #[test]
    fn rejects_malformed_keys() {
        assert!(parse_public_key("abc").is_err());
        assert!(parse_public_key(&"zz".repeat(32)).is_err());
        assert!(parse_public_key(&"00".repeat(31)).is_err());
    }
}
