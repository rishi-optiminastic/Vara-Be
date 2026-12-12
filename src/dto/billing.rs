//! Billing details printed on receipts (audit #40). The GSTIN is only recorded:
//! no tax is calculated.

use serde::Deserialize;

use crate::{dto::ensure, error::AppError};

const GSTIN_CHARS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";

/// Checks a 15-character GSTIN: shape, state code and its check character.
pub fn is_valid_gstin(gstin: &str) -> bool {
    let b = gstin.as_bytes();
    if b.len() != 15 || !b.iter().all(|c| GSTIN_CHARS.contains(c)) {
        return false;
    }
    let digits = |r: std::ops::Range<usize>| b[r].iter().all(u8::is_ascii_digit);
    let letters = |r: std::ops::Range<usize>| b[r].iter().all(u8::is_ascii_uppercase);
    let shape = digits(0..2) && letters(2..7) && digits(7..11) && letters(11..12) && b[13] == b'Z';
    let state: u32 = gstin[0..2].parse().unwrap_or(0);
    let state_ok = (1..=38).contains(&state) || state == 97 || state == 99;
    shape && state_ok && check_char(&b[..14]) == b[14]
}

/// The GSTIN check character (mod-36 with alternating weights 1 and 2).
fn check_char(first14: &[u8]) -> u8 {
    let sum: usize = first14
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let v = GSTIN_CHARS.iter().position(|x| x == c).unwrap_or(0);
            let p = v * if i % 2 == 0 { 1 } else { 2 };
            p / 36 + p % 36
        })
        .sum();
    GSTIN_CHARS[(36 - sum % 36) % 36]
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct BillingProfileInput {
    pub legal_name: String,
    #[serde(default)]
    pub gstin: Option<String>,
    pub address_line1: String,
    #[serde(default)]
    pub address_line2: Option<String>,
    pub city: String,
    pub state: String,
    pub postal_code: String,
}

/// The cleaned values to store.
pub struct BillingProfile {
    pub legal_name: String,
    pub gstin: Option<String>,
    pub address_line1: String,
    pub address_line2: Option<String>,
    pub city: String,
    pub state: String,
    pub postal_code: String,
}

fn clean(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn optional(s: Option<&String>) -> Option<String> {
    s.map(|v| clean(v)).filter(|v| !v.is_empty())
}

fn within(s: &str, min: usize, max: usize) -> bool {
    let n = s.chars().count();
    (min..=max).contains(&n) && !s.chars().any(char::is_control)
}

impl BillingProfileInput {
    pub fn validated(&self) -> Result<BillingProfile, AppError> {
        let p = BillingProfile {
            legal_name: clean(&self.legal_name),
            gstin: optional(self.gstin.as_ref()).map(|g| g.to_uppercase().replace(' ', "")),
            address_line1: clean(&self.address_line1),
            address_line2: optional(self.address_line2.as_ref()),
            city: clean(&self.city),
            state: clean(&self.state),
            postal_code: self.postal_code.trim().to_string(),
        };
        ensure(within(&p.legal_name, 2, 120), "Legal name: use 2–120 characters")?;
        if let Some(g) = &p.gstin {
            ensure(is_valid_gstin(g), "That GSTIN isn't valid. Check the 15 characters.")?;
        }
        ensure(within(&p.address_line1, 3, 200), "Address: use 3–200 characters")?;
        ensure(
            p.address_line2.as_deref().is_none_or(|a| within(a, 1, 200)),
            "Address line 2: up to 200 characters",
        )?;
        ensure(within(&p.city, 2, 80), "City: use 2–80 characters")?;
        ensure(within(&p.state, 2, 80), "State: use 2–80 characters")?;
        ensure(
            p.postal_code.len() == 6
                && p.postal_code.bytes().all(|c| c.is_ascii_digit())
                && !p.postal_code.starts_with('0'),
            "PIN code: 6 digits",
        )?;
        Ok(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_check(first14: &str) -> String {
        format!("{first14}{}", check_char(first14.as_bytes()) as char)
    }

    #[test]
    fn known_valid_gstin_passes() {
        assert!(is_valid_gstin("27AAPFU0939F1ZV"));
        assert!(is_valid_gstin(&with_check("29ABCDE1234F1Z")));
    }

    #[test]
    fn bad_gstins_fail() {
        assert!(!is_valid_gstin("27AAPFU0939F1ZW")); // wrong check character
        assert!(!is_valid_gstin("27AAPFU0939F1Z")); // too short
        assert!(!is_valid_gstin(&with_check("40ABCDE1234F1Z"))); // no such state code
        assert!(!is_valid_gstin(&with_check("29ABCD11234F1Z"))); // digit where a letter goes
        assert!(!is_valid_gstin("27aapfu0939f1zv")); // lowercase is normalised before checking
    }

    fn input(gstin: Option<&str>, pin: &str) -> BillingProfileInput {
        BillingProfileInput {
            legal_name: "  Acme   Retail Pvt Ltd ".into(),
            gstin: gstin.map(Into::into),
            address_line1: "12 MG Road".into(),
            address_line2: Some("   ".into()),
            city: "Pune".into(),
            state: "Maharashtra".into(),
            postal_code: pin.into(),
        }
    }

    #[test]
    fn cleans_and_accepts_a_profile() {
        let p = input(Some("27aapfu0939f1zv"), "411001").validated().unwrap();
        assert_eq!(p.legal_name, "Acme Retail Pvt Ltd");
        assert_eq!(p.gstin.as_deref(), Some("27AAPFU0939F1ZV"));
        assert_eq!(p.address_line2, None);
        assert!(input(None, "411001").validated().is_ok());
    }

    #[test]
    fn rejects_bad_pin_and_gstin() {
        assert!(input(None, "41100").validated().is_err());
        assert!(input(None, "011001").validated().is_err());
        assert!(input(Some("27AAPFU0939F1ZW"), "411001").validated().is_err());
    }
}
