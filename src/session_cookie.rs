//! Better Auth session cookie verification.
//!
//! Format verified against the frontend's installed better-auth 1.6.9 /
//! better-call 1.3.5 (`signCookieValue`):
//! - name: `better-auth.session_token`, or `__Secure-better-auth.session_token`
//!   when the auth host runs on https;
//! - value: `encodeURIComponent(token + "." + base64(HMAC-SHA256(secret, token)))`
//!   with standard, padded base64.
//!
//! The signature is checked (constant time) before the token is ever used for
//! a DB lookup, so a forged or tampered cookie is rejected outright.

use axum_extra::extract::CookieJar;
use base64::{engine::general_purpose::STANDARD, Engine};
use hmac::{Hmac, Mac};
use sha2::Sha256;

const COOKIE_NAMES: [&str; 2] =
    ["__Secure-better-auth.session_token", "better-auth.session_token"];

/// The verified session token from the request's Better Auth cookie.
pub fn session_token(jar: &CookieJar, secret: &str) -> Option<String> {
    COOKIE_NAMES.iter().find_map(|name| jar.get(name)).and_then(|c| verify(c.value(), secret))
}

/// Verifies a raw cookie value (URL-encoded or already decoded).
pub fn verify(raw: &str, secret: &str) -> Option<String> {
    let decoded = percent_decode(raw)?;
    let (token, signature) = decoded.rsplit_once('.')?;
    if token.is_empty() {
        return None;
    }
    let signature = STANDARD.decode(signature).ok()?;
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).ok()?;
    mac.update(token.as_bytes());
    mac.verify_slice(&signature).ok()?;
    Some(token.to_string())
}

/// `%XX` decoding (idempotent for our alphabet: tokens are alphanumeric and
/// base64 never contains '%').
fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = s.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use axum::http::{header::COOKIE, HeaderMap, HeaderValue};

    const SECRET: &str = "test-secret-for-cookie-fixture-0123456789";
    const TOKEN: &str = "Ab3dEfGh1jKlMn0pQrStUvWxYz012345";
    /// Produced by better-call 1.3.5 `signCookieValue(TOKEN, SECRET)`.
    const SIGNED: &str =
        "Ab3dEfGh1jKlMn0pQrStUvWxYz012345.MR2LL%2BsXzk4Dp9EYHtn4SaniW3efzvjvAZmSzaiQ%2FMQ%3D";

    fn jar(cookie: &str) -> CookieJar {
        let mut headers = HeaderMap::new();
        headers.insert(COOKIE, HeaderValue::from_str(cookie).unwrap());
        CookieJar::from_headers(&headers)
    }

    #[test]
    fn accepts_real_better_auth_cookie() {
        assert_eq!(verify(SIGNED, SECRET).as_deref(), Some(TOKEN));
    }

    #[test]
    fn accepts_both_cookie_names() {
        for name in COOKIE_NAMES {
            let jar = jar(&format!("{name}={SIGNED}"));
            assert_eq!(session_token(&jar, SECRET).as_deref(), Some(TOKEN), "{name}");
        }
    }

    #[test]
    fn rejects_wrong_secret_tampering_and_unsigned() {
        assert!(verify(SIGNED, "another-secret-another-secret-0000").is_none());
        let tampered = SIGNED.replacen("Ab3d", "Zb3d", 1);
        assert!(verify(&tampered, SECRET).is_none());
        assert!(verify(TOKEN, SECRET).is_none());
        assert!(verify(&format!("{TOKEN}.sig"), SECRET).is_none());
        assert!(session_token(&jar(&format!("session_token={SIGNED}")), SECRET).is_none());
    }
}
