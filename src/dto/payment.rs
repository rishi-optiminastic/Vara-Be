use serde::Deserialize;

use crate::{
    error::{AppError, AppResult},
    razorpay::RzpPayment,
};

/// Smallest and largest single top-up, in paise (₹100 to ₹5,00,000).
pub const MIN_TOPUP_PAISE: i64 = 10_000;
pub const MAX_TOPUP_PAISE: i64 = 50_000_000;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TopupOrderInput {
    #[serde(rename = "amountInr")]
    pub amount_inr: f64,
}

impl TopupOrderInput {
    /// Whole paise, at most two decimals, within the allowed range.
    pub fn paise(&self) -> AppResult<i64> {
        let raw = self.amount_inr * 100.0;
        if !raw.is_finite() {
            return Err(AppError::Validation("Enter an amount in rupees".into()));
        }
        let paise = raw.round();
        if (raw - paise).abs() > 1e-6 {
            return Err(AppError::Validation("Use at most two decimal places".into()));
        }
        let paise = paise as i64;
        if !(MIN_TOPUP_PAISE..=MAX_TOPUP_PAISE).contains(&paise) {
            return Err(AppError::Validation("Top-ups must be between ₹100 and ₹5,00,000".into()));
        }
        Ok(paise)
    }
}

/// The three values Razorpay checkout hands to the success handler.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TopupVerifyInput {
    #[serde(rename = "razorpayOrderId")]
    pub order_id: String,
    #[serde(rename = "razorpayPaymentId")]
    pub payment_id: String,
    #[serde(rename = "razorpaySignature")]
    pub signature: String,
}

#[derive(Debug, Deserialize)]
pub struct WebhookEvent {
    pub event: String,
    #[serde(default)]
    pub payload: WebhookPayload,
}

#[derive(Debug, Default, Deserialize)]
pub struct WebhookPayload {
    pub payment: Option<WebhookEntity<RzpPayment>>,
}

#[derive(Debug, Deserialize)]
pub struct WebhookEntity<T> {
    pub entity: T,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paise(v: f64) -> AppResult<i64> {
        TopupOrderInput { amount_inr: v }.paise()
    }

    #[test]
    fn amount_rules() {
        assert_eq!(paise(100.0).unwrap(), 10_000);
        assert_eq!(paise(1234.56).unwrap(), 123_456);
        assert!(paise(99.99).is_err());
        assert!(paise(500_000.01).is_err());
        assert!(paise(10.005).is_err());
        assert!(paise(f64::NAN).is_err());
    }
}
