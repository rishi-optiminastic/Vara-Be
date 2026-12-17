//! Encryption of stored OAuth refresh tokens (AES-256-GCM) and random values
//! for the sign-in state and PKCE verifier.
//!
//! Stored form: `v1:` + base64url(nonce || ciphertext || tag). The advertiser
//! id is bound as associated data, so a token copied to another advertiser's
//! row fails to decrypt.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use ring::{
    aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN},
    digest,
    rand::{SecureRandom, SystemRandom},
};

const PREFIX: &str = "v1:";

pub struct TokenCipher {
    key: LessSafeKey,
    rng: SystemRandom,
}

impl TokenCipher {
    /// `key_b64` must decode (standard or URL-safe base64) to exactly 32 bytes.
    pub fn from_base64(key_b64: &str) -> Option<Self> {
        use base64::engine::general_purpose::STANDARD;
        let raw = STANDARD.decode(key_b64.trim()).or_else(|_| B64.decode(key_b64.trim())).ok()?;
        let unbound = UnboundKey::new(&AES_256_GCM, &raw).ok()?;
        Some(Self { key: LessSafeKey::new(unbound), rng: SystemRandom::new() })
    }

    pub fn encrypt(&self, plaintext: &str, bound_to: &str) -> Option<String> {
        let mut nonce = [0u8; NONCE_LEN];
        self.rng.fill(&mut nonce).ok()?;
        let mut buf = plaintext.as_bytes().to_vec();
        self.key
            .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(bound_to.as_bytes()), &mut buf)
            .ok()?;
        let mut out = nonce.to_vec();
        out.extend_from_slice(&buf);
        Some(format!("{PREFIX}{}", B64.encode(out)))
    }

    pub fn decrypt(&self, stored: &str, bound_to: &str) -> Option<String> {
        let raw = B64.decode(stored.strip_prefix(PREFIX)?).ok()?;
        if raw.len() <= NONCE_LEN {
            return None;
        }
        let (nonce, sealed) = raw.split_at(NONCE_LEN);
        let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
        let mut buf = sealed.to_vec();
        let plain = self.key.open_in_place(nonce, Aad::from(bound_to.as_bytes()), &mut buf).ok()?;
        String::from_utf8(plain.to_vec()).ok()
    }
}

/// `n` random bytes as base64url (for state values and PKCE verifiers).
pub fn random_token(n: usize) -> Option<String> {
    let mut bytes = vec![0u8; n];
    SystemRandom::new().fill(&mut bytes).ok()?;
    Some(B64.encode(bytes))
}

/// base64url(SHA-256(input)): the PKCE S256 challenge, and how states are stored.
pub fn sha256_b64(input: &str) -> String {
    B64.encode(digest::digest(&digest::SHA256, input.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cipher() -> TokenCipher {
        TokenCipher::from_base64("MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY=").unwrap()
    }

    #[test]
    fn round_trips_and_is_randomised() {
        let c = cipher();
        let a = c.encrypt("1//refresh-token", "adv_1").unwrap();
        let b = c.encrypt("1//refresh-token", "adv_1").unwrap();
        assert_ne!(a, b);
        assert!(!a.contains("refresh"));
        assert_eq!(c.decrypt(&a, "adv_1").as_deref(), Some("1//refresh-token"));
    }

    #[test]
    fn refuses_other_advertiser_tampering_and_wrong_key() {
        let c = cipher();
        let a = c.encrypt("secret", "adv_1").unwrap();
        assert_eq!(c.decrypt(&a, "adv_2"), None);
        let mut t = a.clone();
        t.pop();
        t.push(if a.ends_with('A') { 'B' } else { 'A' });
        assert_eq!(c.decrypt(&t, "adv_1"), None);
        let other = TokenCipher::from_base64("ZmVkY2JhOTg3NjU0MzIxMGZlZGNiYTk4NzY1NDMyMTA=").unwrap();
        assert_eq!(other.decrypt(&a, "adv_1"), None);
    }

    #[test]
    fn rejects_short_keys() {
        assert!(TokenCipher::from_base64("c2hvcnQ=").is_none());
    }

    #[test]
    fn pkce_challenge_is_base64url_sha256() {
        // Expected value computed independently with Python's hashlib + urlsafe_b64encode.
        assert_eq!(
            sha256_b64("dBjftJeZ4CVP-mB92K1uhbF1J_xOgy7W29fHWl8PUmA"),
            "6hqoWV4zzVtcUds8xOtvXTNyDQiQRJ8sYaIbxET8Q8Q"
        );
    }
}
