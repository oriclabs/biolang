//! Signatures on the BioLang Registry's package manifests.
//!
//! A package manifest lists every file of a version with its SHA-256, so a
//! valid signature over the manifest's bytes vouches for the whole package.
//! The registry index carries the signature beside the manifest's own
//! SHA-256: `"signature": {"keyId": "...", "ed25519": "<base64>"}`.
//!
//! The index and the manifests are served from places an attacker could
//! change (a repository, a CDN, a mirror). The signing key is not there: it is
//! a secret of the release workflow, and only its public half is built into
//! BioLang (`registry-keys.txt`). Whoever changes the served files therefore
//! cannot make a manifest BioLang accepts.

use base64::Engine;
use serde::{Deserialize, Serialize};

/// A signature as the registry index carries it.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ManifestSignature {
    /// Which key signed: the first 16 hex digits of the SHA-256 of its public half.
    pub key_id: String,
    /// The Ed25519 signature of the manifest's bytes, base64.
    pub ed25519: String,
}

/// A public key BioLang trusts to sign manifests.
#[derive(Clone, Debug)]
pub struct TrustedKey {
    pub id: String,
    pub public: Vec<u8>,
}

/// The keys built into this BioLang.
pub fn built_in_keys() -> Vec<TrustedKey> {
    parse_keys(include_str!("registry-keys.txt"))
}

/// Keys in the `registry-keys.txt` format: `<id> <base64>` per line, `#`
/// comments. A line that does not make a 32-byte key is left out.
pub fn parse_keys(text: &str) -> Vec<TrustedKey> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let id = parts.next()?.to_string();
            let public = base64::engine::general_purpose::STANDARD
                .decode(parts.next()?)
                .ok()?;
            (public.len() == 32).then_some(TrustedKey { id, public })
        })
        .collect()
}

/// The id of a public key: the first 16 hex digits of its SHA-256.
pub fn key_id(public: &[u8]) -> String {
    use sha2::Digest;
    let digest = sha2::Sha256::digest(public);
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// Whether `signature` (base64) is `key`'s Ed25519 signature of `message`.
pub fn ed25519_verifies(key: &TrustedKey, message: &[u8], signature: &str) -> bool {
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(signature.trim()) else {
        return false;
    };
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, &key.public)
        .verify(message, &bytes)
        .is_ok()
}

/// Check that `signature` is a valid signature of `manifest` by one of
/// `keys`. The error says what is wrong in words a user can act on.
pub fn verify_manifest(
    what: &str,
    manifest: &[u8],
    signature: Option<&ManifestSignature>,
    keys: &[TrustedKey],
) -> Result<(), String> {
    let Some(signature) = signature else {
        return Err(format!(
            "{what} is not signed, and BioLang installs only packages the registry has \
             signed. Nothing was installed."
        ));
    };
    if keys.is_empty() {
        return Err(format!(
            "this BioLang has no registry key to check {what}'s signature with, so it \
             installs nothing from the registry. A released BioLang has one."
        ));
    }
    let Some(key) = keys.iter().find(|key| key.id == signature.key_id) else {
        return Err(format!(
            "{what} is signed with key {}, which this BioLang does not know. Upgrade \
             BioLang if the registry has a new key; otherwise the signature is not the \
             registry's. Nothing was installed.",
            signature.key_id
        ));
    };
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(signature.ed25519.trim())
        .map_err(|_| format!("{what}'s signature is not valid base64. Nothing was installed."))?;
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, &key.public)
        .verify(manifest, &bytes)
        .map_err(|_| {
            format!(
                "{what}'s signature does not match its manifest: the manifest was changed \
                 after it was signed, or was signed by someone else. Nothing was installed."
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::KeyPair;

    fn new_pair() -> (ring::signature::Ed25519KeyPair, TrustedKey) {
        let rng = ring::rand::SystemRandom::new();
        let pkcs8 = ring::signature::Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let pair = ring::signature::Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let public = pair.public_key().as_ref().to_vec();
        let key = TrustedKey {
            id: key_id(&public),
            public,
        };
        (pair, key)
    }

    fn sign(pair: &ring::signature::Ed25519KeyPair, id: &str, bytes: &[u8]) -> ManifestSignature {
        ManifestSignature {
            key_id: id.to_string(),
            ed25519: base64::engine::general_purpose::STANDARD.encode(pair.sign(bytes)),
        }
    }

    #[test]
    fn a_manifest_signed_by_a_trusted_key_is_accepted() {
        let (pair, key) = new_pair();
        let manifest = br#"{"id":"oriclabs/apis","version":"1.10.1"}"#;
        let signature = sign(&pair, &key.id, manifest);
        verify_manifest("apis", manifest, Some(&signature), &[key]).unwrap();
    }

    #[test]
    fn a_changed_manifest_an_unknown_key_or_no_signature_is_refused() {
        let (pair, key) = new_pair();
        let manifest = br#"{"id":"oriclabs/apis","version":"1.10.1"}"#;
        let signature = sign(&pair, &key.id, manifest);
        let changed = br#"{"id":"oriclabs/apis","version":"1.10.2"}"#;
        let error = verify_manifest("apis", changed, Some(&signature), &[key.clone()]).unwrap_err();
        assert!(error.contains("does not match"), "{error}");

        let (other, other_key) = new_pair();
        let forged = sign(&other, &key.id, manifest);
        assert!(verify_manifest("apis", manifest, Some(&forged), &[key.clone()]).is_err());
        let unknown = sign(&other, &other_key.id, manifest);
        let error = verify_manifest("apis", manifest, Some(&unknown), &[key.clone()]).unwrap_err();
        assert!(error.contains("does not know"), "{error}");

        let error = verify_manifest("apis", manifest, None, &[key]).unwrap_err();
        assert!(error.contains("not signed"), "{error}");
        let error = verify_manifest("apis", manifest, Some(&signature), &[]).unwrap_err();
        assert!(error.contains("no registry key"), "{error}");
    }

    #[test]
    fn the_key_list_reads_ids_and_keys_and_skips_the_rest() {
        let (_, key) = new_pair();
        let text = format!(
            "# comment\n\n{} {}\nbroken line\nshort AAAA\n",
            key.id,
            base64::engine::general_purpose::STANDARD.encode(&key.public)
        );
        let keys = parse_keys(&text);
        assert_eq!(keys.len(), 1);
        assert_eq!(keys[0].id, key.id);
        // The built-in list parses (empty until the release key is added).
        let _ = built_in_keys();
    }

    /// A signature made the way scripts/apis/registry-manifest.mjs makes one
    /// (Node's crypto, a throwaway key whose private half was never kept),
    /// with the key id that scripts/registry/make-signing-key.mjs writes.
    #[test]
    fn a_signature_from_the_publishing_scripts_verifies_here() {
        let public = "WVGM6kNZelPWGXQLiyDMQSTVCZv5TpDYh74EdCJxvCg=";
        let keys = parse_keys(&format!("9f39a1f4ee23c75c {public}\n"));
        assert_eq!(keys.len(), 1);
        assert_eq!(key_id(&keys[0].public), "9f39a1f4ee23c75c");
        let signature = ManifestSignature {
            key_id: "9f39a1f4ee23c75c".into(),
            ed25519: "E2os6JsbJ4K6CKlQZyNyeaYe39ClItCYT/rP/NYkhFkgfZA6ZvH/+M2/QyxR9LTB5LyJjar9pi/QcU24HLqCAA==".into(),
        };
        let message = b"{\"id\":\"oriclabs/apis\",\"version\":\"1.10.0\"}\n";
        verify_manifest("apis", message, Some(&signature), &keys).unwrap();
        assert!(verify_manifest("apis", b"other", Some(&signature), &keys).is_err());
    }
}
