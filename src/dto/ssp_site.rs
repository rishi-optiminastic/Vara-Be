//! Inputs for the SSP "Sites" and "Brand safety" pages.

use serde::Deserialize;

use crate::dto::ensure;
use crate::dto::onboarding::{normalize_site, site_host};
use crate::enums::Vertical;
use crate::error::{AppError, AppResult};

const MAX_BLOCKED_DOMAINS: usize = 200;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AddSiteInput {
    pub website: String,
}

impl AddSiteInput {
    /// `(url, domain)` for a valid site.
    pub fn clean(&self) -> AppResult<(String, String)> {
        let url = normalize_site(&self.website);
        ensure(url.as_deref().is_some_and(crate::helpers::validation::is_url), "Enter your website, e.g. example.com")?;
        let url = url.unwrap_or_default();
        let domain = site_host(&url);
        Ok((url, domain))
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrandSafetyInput {
    #[serde(default, rename = "blockedVerticals")]
    pub blocked_verticals: Vec<Vertical>,
    #[serde(default, rename = "blockedDomains")]
    pub blocked_domains: Vec<String>,
}

impl BrandSafetyInput {
    /// De-duplicated categories and lower-case advertiser hosts.
    pub fn clean(&self) -> AppResult<(Vec<Vertical>, Vec<String>)> {
        ensure(self.blocked_domains.len() <= MAX_BLOCKED_DOMAINS, "Block at most 200 domains")?;
        let mut domains = Vec::new();
        for raw in self.blocked_domains.iter().map(|d| d.trim()).filter(|d| !d.is_empty()) {
            let url = normalize_site(raw);
            ensure(url.is_some(), &format!("\"{}\" isn't a valid domain", truncate(raw)))?;
            domains.push(site_host(&url.unwrap_or_default()));
        }
        domains.sort();
        domains.dedup();
        let mut verticals = self.blocked_verticals.clone();
        verticals.sort_by_key(|v| format!("{v:?}"));
        verticals.dedup();
        Ok((verticals, domains))
    }
}

fn truncate(s: &str) -> String {
    s.chars().take(40).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_brand_safety() {
        let input = BrandSafetyInput {
            blocked_verticals: vec![],
            blocked_domains: vec![" https://www.Spam.com/x ".into(), "spam.com".into(), "".into()],
        };
        assert_eq!(input.clean().unwrap().1, vec!["spam.com"]);
        let bad = BrandSafetyInput { blocked_verticals: vec![], blocked_domains: vec!["not a domain".into()] };
        assert!(bad.clean().is_err());
        assert_eq!(AddSiteInput { website: "Blog.Example.in/".into() }.clean().unwrap().1, "blog.example.in");
        assert!(AddSiteInput { website: "localhost".into() }.clean().is_err());
    }
}

/// Site-wide ad formats a publisher can switch on ("By site" settings).
pub const AD_FORMATS: [&str; 5] = ["SIDE_RAILS", "ANCHOR", "TOP_ANCHOR", "VIGNETTE", "IN_PAGE"];

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SiteAdSettingsInput {
    pub auto_ads: bool,
    pub formats: Vec<String>,
}

impl SiteAdSettingsInput {
    /// Known formats only, without duplicates, in a fixed order.
    pub fn clean(&self) -> AppResult<Vec<String>> {
        if let Some(bad) = self.formats.iter().find(|f| !AD_FORMATS.contains(&f.as_str())) {
            return Err(AppError::Validation(format!("Unknown ad format: {bad}")));
        }
        Ok(AD_FORMATS.iter().filter(|f| self.formats.iter().any(|x| x == *f)).map(|f| f.to_string()).collect())
    }
}
