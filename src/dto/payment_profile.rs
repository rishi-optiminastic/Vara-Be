//! SSP "Tell us about you": payee name and address (India only).

use serde::{Deserialize, Serialize};

use crate::dto::ensure;
use crate::error::AppResult;

/// Indian states and union territories (frontend `INDIAN_STATES` must match).
pub const INDIAN_STATES: [&str; 36] = [
    "Andaman and Nicobar Islands", "Andhra Pradesh", "Arunachal Pradesh", "Assam", "Bihar",
    "Chandigarh", "Chhattisgarh", "Dadra and Nagar Haveli and Daman and Diu", "Delhi", "Goa",
    "Gujarat", "Haryana", "Himachal Pradesh", "Jammu and Kashmir", "Jharkhand", "Karnataka",
    "Kerala", "Ladakh", "Lakshadweep", "Madhya Pradesh", "Maharashtra", "Manipur", "Meghalaya",
    "Mizoram", "Nagaland", "Odisha", "Puducherry", "Punjab", "Rajasthan", "Sikkim",
    "Tamil Nadu", "Telangana", "Tripura", "Uttar Pradesh", "Uttarakhand", "West Bengal",
];

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PaymentProfileInput {
    #[serde(rename = "accountType")]
    pub account_type: String,
    pub name: String,
    #[serde(rename = "addressLine1")]
    pub address_line1: String,
    #[serde(default, rename = "addressLine2")]
    pub address_line2: Option<String>,
    pub city: String,
    #[serde(rename = "postalCode")]
    pub postal_code: String,
    pub state: String,
    #[serde(default)]
    pub phone: Option<String>,
}

fn text(s: &str, max: usize, msg: &str) -> AppResult<String> {
    let t = s.trim();
    ensure(!t.is_empty() && t.chars().count() <= max && !t.chars().any(char::is_control), msg)?;
    Ok(t.to_string())
}

fn optional(s: Option<&str>) -> Option<String> {
    s.map(str::trim).filter(|t| !t.is_empty()).map(str::to_string)
}

/// `+91 98765 43210` -> `9876543210`; Indian mobiles start with 6-9.
pub fn normalize_phone(raw: &str) -> Option<String> {
    let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
    let local = match digits.len() {
        10 => digits,
        12 if digits.starts_with("91") => digits[2..].to_string(),
        11 if digits.starts_with('0') => digits[1..].to_string(),
        _ => return None,
    };
    local.starts_with(['6', '7', '8', '9']).then_some(local)
}

impl PaymentProfileInput {
    /// Trimmed, validated copy.
    pub fn clean(&self) -> AppResult<Self> {
        ensure(matches!(self.account_type.as_str(), "INDIVIDUAL" | "ORGANIZATION"), "Choose an account type")?;
        let pin = self.postal_code.trim();
        ensure(pin.len() == 6 && pin.chars().all(|c| c.is_ascii_digit()) && !pin.starts_with('0'), "Enter a valid 6-digit PIN code")?;
        ensure(INDIAN_STATES.contains(&self.state.as_str()), "Choose your state")?;
        let line2 = optional(self.address_line2.as_deref());
        ensure(line2.as_ref().is_none_or(|l| l.chars().count() <= 120), "Address line 2 is too long")?;
        let phone = match optional(self.phone.as_deref()) {
            Some(p) => Some(normalize_phone(&p).ok_or_else(|| crate::error::AppError::Validation("Enter a valid 10-digit mobile number".into()))?),
            None => None,
        };
        Ok(Self {
            account_type: self.account_type.clone(),
            name: text(&self.name, 120, "Enter the name for payments")?,
            address_line1: text(&self.address_line1, 120, "Enter your address")?,
            address_line2: line2,
            city: text(&self.city, 80, "Enter your city")?,
            postal_code: pin.to_string(),
            state: self.state.clone(),
            phone,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> PaymentProfileInput {
        PaymentProfileInput {
            account_type: "INDIVIDUAL".into(), name: " Asha Rao ".into(), address_line1: "12 MG Road".into(),
            address_line2: Some("  ".into()), city: "Jaipur".into(), postal_code: "302001".into(),
            state: "Rajasthan".into(), phone: Some("+91 98765 43210".into()),
        }
    }

    #[test]
    fn cleans_and_validates() {
        let c = input().clean().unwrap();
        assert_eq!((c.name.as_str(), c.address_line2, c.phone.as_deref()), ("Asha Rao", None, Some("9876543210")));
        assert!(PaymentProfileInput { postal_code: "02001".into(), ..input() }.clean().is_err());
        assert!(PaymentProfileInput { state: "Texas".into(), ..input() }.clean().is_err());
        assert!(PaymentProfileInput { phone: Some("12345".into()), ..input() }.clean().is_err());
        assert!(PaymentProfileInput { account_type: "TRUST".into(), ..input() }.clean().is_err());
        assert_eq!(normalize_phone("09876543210").as_deref(), Some("9876543210"));
        assert_eq!(normalize_phone("5876543210"), None);
    }
}
