//! Minimal Razorpay client: create orders, fetch and capture payments, and
//! verify the two signatures Razorpay produces. The key secret and webhook
//! secret never leave this process.

use std::time::Duration;

use hmac::{Hmac, Mac};
use once_cell::sync::Lazy;
use regex::Regex;
use serde::Deserialize;
use serde_json::json;
use sha2::Sha256;

use crate::error::{AppError, AppResult};

const DEFAULT_API: &str = "https://api.razorpay.com/v1";

static PAYMENT_ID: Lazy<Regex> = Lazy::new(|| Regex::new(r"^pay_[A-Za-z0-9]{6,40}$").unwrap());
static ORDER_ID: Lazy<Regex> = Lazy::new(|| Regex::new(r"^order_[A-Za-z0-9]{6,40}$").unwrap());

pub fn valid_payment_id(id: &str) -> bool {
    PAYMENT_ID.is_match(id)
}

pub fn valid_order_id(id: &str) -> bool {
    ORDER_ID.is_match(id)
}

#[derive(Clone)]
pub struct Razorpay {
    http: reqwest::Client,
    api: String,
    key_id: String,
    key_secret: String,
    webhook_secret: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct RzpOrder {
    pub id: String,
    pub amount: i64,
    pub currency: String,
}

/// One line of Razorpay's settlement recon report (amounts in paise).
#[derive(Debug, Clone, Deserialize)]
pub struct RzpReconItem {
    pub entity_id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub amount: i64,
    #[serde(default)]
    pub fee: Option<i64>,
    #[serde(default)]
    pub settlement_id: Option<String>,
    #[serde(default)]
    pub order_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RzpCollection<T> {
    items: Vec<T>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RzpPayment {
    pub id: String,
    pub order_id: Option<String>,
    pub amount: i64,
    pub currency: String,
    pub status: String,
    #[serde(default)]
    pub error_description: Option<String>,
}

fn env_nonempty(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

impl Razorpay {
    /// None when RAZORPAY_KEY_ID / RAZORPAY_KEY_SECRET are not set (top-ups disabled).
    pub fn from_env() -> Option<Self> {
        let key_id = env_nonempty("RAZORPAY_KEY_ID")?;
        let key_secret = env_nonempty("RAZORPAY_KEY_SECRET")?;
        let http = reqwest::Client::builder().timeout(Duration::from_secs(15)).build().ok()?;
        // RAZORPAY_API_BASE exists for local tests against a mock; production uses the default.
        let api = env_nonempty("RAZORPAY_API_BASE").unwrap_or_else(|| DEFAULT_API.to_string());
        Some(Self { http, api, key_id, key_secret, webhook_secret: env_nonempty("RAZORPAY_WEBHOOK_SECRET") })
    }

    pub fn key_id(&self) -> &str {
        &self.key_id
    }

    pub fn has_webhook_secret(&self) -> bool {
        self.webhook_secret.is_some()
    }

    pub async fn create_order(&self, amount_paise: i64, receipt: &str, advertiser_id: &str) -> AppResult<RzpOrder> {
        let body = json!({
            "amount": amount_paise,
            "currency": "INR",
            "receipt": receipt,
            "notes": { "advertiserId": advertiser_id, "purpose": "wallet_topup" },
        });
        let req = self.http.post(format!("{}/orders", self.api)).json(&body);
        self.send(req, "create order").await
    }

    pub async fn fetch_payment(&self, payment_id: &str) -> AppResult<RzpPayment> {
        if !valid_payment_id(payment_id) {
            return Err(AppError::Validation("Invalid payment id".into()));
        }
        self.send(self.http.get(format!("{}/payments/{payment_id}", self.api)), "fetch payment").await
    }

    pub async fn capture(&self, payment_id: &str, amount_paise: i64) -> AppResult<RzpPayment> {
        if !valid_payment_id(payment_id) {
            return Err(AppError::Validation("Invalid payment id".into()));
        }
        let req = self
            .http
            .post(format!("{}/payments/{payment_id}/capture", self.api))
            .json(&json!({ "amount": amount_paise, "currency": "INR" }));
        self.send(req, "capture payment").await
    }

    /// Every recon line for one settlement day, following pagination.
    pub async fn settlement_recon(&self, day: chrono::NaiveDate) -> AppResult<Vec<RzpReconItem>> {
        use chrono::Datelike;
        const PAGE: usize = 1000;
        let mut all = Vec::new();
        loop {
            let url = format!(
                "{}/settlements/recon/combined?year={}&month={}&day={}&count={PAGE}&skip={}",
                self.api, day.year(), day.month(), day.day(), all.len()
            );
            let page: RzpCollection<RzpReconItem> = self.send(self.http.get(url), "fetch settlements").await?;
            let n = page.items.len();
            all.extend(page.items);
            if n < PAGE {
                return Ok(all);
            }
        }
    }

    async fn send<T: serde::de::DeserializeOwned>(&self, req: reqwest::RequestBuilder, what: &str) -> AppResult<T> {
        let res = req
            .basic_auth(&self.key_id, Some(&self.key_secret))
            .send()
            .await
            .map_err(|e| AppError::Internal(format!("razorpay {what}: {e}")))?;
        let status = res.status();
        if status.is_client_error() {
            tracing::warn!(%status, what, "razorpay rejected request");
            return Err(AppError::Validation(format!("Razorpay could not {what}")));
        }
        if !status.is_success() {
            return Err(AppError::Internal(format!("razorpay {what}: HTTP {status}")));
        }
        res.json::<T>().await.map_err(|e| AppError::Internal(format!("razorpay {what}: {e}")))
    }

    /// Checkout handler signature: HMAC-SHA256(key_secret, "order_id|payment_id").
    pub fn checkout_signature_ok(&self, order_id: &str, payment_id: &str, signature: &str) -> bool {
        hmac_hex_ok(&self.key_secret, format!("{order_id}|{payment_id}").as_bytes(), signature)
    }

    /// Webhook signature: HMAC-SHA256(webhook_secret, raw body). None if no secret is configured.
    pub fn webhook_signature_ok(&self, body: &[u8], signature: &str) -> Option<bool> {
        let secret = self.webhook_secret.as_deref()?;
        Some(hmac_hex_ok(secret, body, signature))
    }
}

/// Constant-time comparison of a hex HMAC-SHA256 signature.
fn hmac_hex_ok(secret: &str, message: &[u8], signature_hex: &str) -> bool {
    let Some(expected) = decode_hex(signature_hex.trim()) else { return false };
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(secret.as_bytes()) else { return false };
    mac.update(message);
    mac.verify_slice(&expected).is_ok()
}

fn decode_hex(s: &str) -> Option<Vec<u8>> {
    if s.len() != 64 || !s.is_ascii() {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sign(secret: &str, msg: &[u8]) -> String {
        let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
        mac.update(msg);
        mac.finalize().into_bytes().iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn signature_round_trip() {
        let sig = sign("s3cret", b"order_abc123|pay_xyz789");
        assert!(hmac_hex_ok("s3cret", b"order_abc123|pay_xyz789", &sig));
        assert!(!hmac_hex_ok("other", b"order_abc123|pay_xyz789", &sig));
        assert!(!hmac_hex_ok("s3cret", b"order_abc123|pay_tampered", &sig));
        assert!(!hmac_hex_ok("s3cret", b"x", "not-hex"));
    }

    #[test]
    fn ids_are_strict() {
        assert!(valid_payment_id("pay_N1a2b3c4d5"));
        assert!(!valid_payment_id("pay_../../orders"));
        assert!(valid_order_id("order_N1a2b3c4d5"));
        assert!(!valid_order_id("order_1;drop"));
    }
}
