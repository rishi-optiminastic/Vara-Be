use serde::Deserialize;

use crate::dto::ensure;
use crate::error::AppResult;
use crate::helpers::validation::{is_email, is_url};

/// Values the frontend business-type select can send. Stored as a plain
/// string on `advertiser.businessType`.
pub const BUSINESS_TYPES: &[&str] = &[
    "ECOMMERCE",
    "FINANCE",
    "EDUCATION",
    "TECHNOLOGY",
    "GAMING",
    "ENTERTAINMENT",
    "TRAVEL",
    "HEALTH",
    "REAL_ESTATE",
    "AUTOMOTIVE",
    "FOOD",
    "AGENCY",
    "OTHER",
];

// DSP advertiser onboarding.
#[derive(Debug, Deserialize)]
pub struct AdvertiserOnboardingInput {
    #[serde(rename = "projectName")]
    pub project_name: String,
    #[serde(default, rename = "websiteUrl")]
    pub website_url: Option<String>,
    #[serde(default, rename = "contactEmail")]
    pub contact_email: Option<String>,
    #[serde(default, rename = "telegramHandle")]
    pub telegram_handle: Option<String>,
    #[serde(default, rename = "discordHandle")]
    pub discord_handle: Option<String>,
    #[serde(default, rename = "businessType")]
    pub business_type: Option<String>,
}

/// Trim an optional string and collapse blank values to `None`.
pub fn non_blank(v: &Option<String>) -> Option<String> {
    v.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

impl AdvertiserOnboardingInput {
    pub fn validate(&self) -> AppResult<()> {
        ensure(self.project_name.trim().len() >= 2, "Project name too short")?;
        if let Some(url) = non_blank(&self.website_url) {
            ensure(is_url(&url), "Enter a valid URL")?;
        }
        if let Some(e) = non_blank(&self.contact_email) {
            ensure(is_email(&e), "Enter a valid email")?;
        }
        for (handle, label) in
            [(&self.telegram_handle, "Telegram handle"), (&self.discord_handle, "Discord handle")]
        {
            if let Some(h) = non_blank(handle) {
                ensure(h.len() <= 64, &format!("{label} too long"))?;
            }
        }
        if let Some(bt) = non_blank(&self.business_type) {
            ensure(BUSINESS_TYPES.contains(&bt.as_str()), "Pick a valid business type")?;
        }
        Ok(())
    }
}

/// Body of `PATCH /api/me/dsp/profile`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileInput {
    pub name: String,
}

impl ProfileInput {
    /// The trimmed name, 2-80 characters, without control characters.
    pub fn validated_name(&self) -> AppResult<String> {
        let name = self.name.trim();
        let len = name.chars().count();
        ensure((2..=80).contains(&len), "Name must be 2-80 characters")?;
        ensure(!name.chars().any(char::is_control), "Name can't contain line breaks")?;
        Ok(name.to_string())
    }
}

/// Version of the publisher terms shown on the onboarding screen. Bump it
/// whenever the terms text changes (frontend `PUBLISHER_TERMS_VERSION`).
pub const PUBLISHER_TERMS_VERSION: &str = "2026-12-07";
/// Payout countries supported today (INR payouts only).
const PAYOUT_COUNTRIES: [&str; 1] = ["IN"];

/// Body of `POST /api/ssp/onboarding` ("Let's get you started").
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SspOnboardingInput {
    /// The publisher's site. Required unless `noSiteYet`.
    #[serde(default)]
    pub website: Option<String>,
    #[serde(default, rename = "noSiteYet")]
    pub no_site_yet: bool,
    #[serde(rename = "wantsSuggestions")]
    pub wants_suggestions: bool,
    #[serde(rename = "paymentCountry")]
    pub payment_country: String,
    #[serde(rename = "acceptTerms")]
    pub accept_terms: bool,
    #[serde(rename = "termsVersion")]
    pub terms_version: String,
}

impl SspOnboardingInput {
    /// Validates the input and returns the normalised site URL, if any.
    pub fn validate(&self) -> AppResult<Option<String>> {
        ensure(self.accept_terms, "Accept the terms to continue")?;
        ensure(
            self.terms_version == PUBLISHER_TERMS_VERSION,
            "The terms have changed. Reload the page and accept them again",
        )?;
        ensure(
            PAYOUT_COUNTRIES.contains(&self.payment_country.as_str()),
            "Choose a supported payment country",
        )?;
        if self.no_site_yet {
            return Ok(None);
        }
        let site = normalize_site(self.website.as_deref().unwrap_or_default());
        ensure(site.as_deref().is_some_and(is_url), "Enter your website, e.g. example.com")?;
        Ok(site)
    }
}

/// `example.com/` -> `https://example.com`. Only http(s) sites with a dotted host.
pub fn normalize_site(raw: &str) -> Option<String> {
    let raw = raw.trim().trim_end_matches('/');
    if raw.is_empty() || raw.len() > 255 || raw.chars().any(char::is_whitespace) {
        return None;
    }
    let url = if raw.contains("://") { raw.to_string() } else { format!("https://{raw}") };
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host_ok =
        host.contains('.') && !host.starts_with('.') && !host.ends_with('.') && !host.contains('@');
    host_ok.then_some(url)
}

/// Host part of a normalised site URL, used as the publisher's display name.
pub fn site_host(url: &str) -> String {
    let rest = url.split("://").nth(1).unwrap_or(url);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    host.trim_start_matches("www.").to_lowercase()
}

#[cfg(test)]
mod ssp_onboarding_tests {
    use super::*;

    #[test]
    fn normalizes_sites() {
        assert_eq!(normalize_site(" Example.com/ ").as_deref(), Some("https://Example.com"));
        assert_eq!(
            normalize_site("http://blog.example.in/x").as_deref(),
            Some("http://blog.example.in/x")
        );
        assert_eq!(normalize_site("localhost"), None);
        assert_eq!(normalize_site("javascript:alert(1)"), None);
        assert_eq!(normalize_site("ftp://example.com"), None);
        assert_eq!(normalize_site("a b.com"), None);
        assert_eq!(site_host("https://www.Example.com/path"), "example.com");
    }
}

#[cfg(test)]
mod profile_tests {
    use super::ProfileInput;

    fn check(name: &str) -> Result<String, String> {
        ProfileInput { name: name.into() }.validated_name().map_err(|e| e.to_string())
    }

    #[test]
    fn trims_and_accepts_normal_names() {
        assert_eq!(check("  Asha Verma  ").unwrap(), "Asha Verma");
        assert_eq!(check("Jo").unwrap(), "Jo");
        assert_eq!(check("रवि कुमार").unwrap(), "रवि कुमार");
    }

    #[test]
    fn rejects_too_short_too_long_and_line_breaks() {
        assert!(check(" a ").is_err());
        assert!(check(&"x".repeat(81)).is_err());
        assert!(check("Asha\nVerma").is_err());
    }
}
