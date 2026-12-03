//! Saved targeting audiences. The whole rule set is one JSON document; it is
//! parsed into these strict types (unknown fields and values are rejected)
//! and re-serialised, so only well-formed rules ever reach the database.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::dto::ensure;
use crate::error::AppResult;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RuleMode {
    Include,
    Exclude,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    Desktop,
    Phone,
    Tablet,
    ConnectedDevice,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Os {
    Windows,
    Linux,
    Macos,
    Android,
    Ios,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Browser {
    Chrome,
    Safari,
    Firefox,
    Opera,
    Ie,
    Edge,
    Samsung,
    Miui,
    AndroidWebview,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GeoRule {
    pub country: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub city: Option<String>,
    pub mode: RuleMode,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ListRule<T> {
    pub mode: RuleMode,
    pub values: Vec<T>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LanguageRule {
    pub code: String,
    pub mode: RuleMode,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AudienceRules {
    pub geo: Vec<GeoRule>,
    pub devices: Vec<DeviceKind>,
    pub os: ListRule<Os>,
    pub browsers: ListRule<Browser>,
    pub languages: Vec<LanguageRule>,
    /// 7 days (Mon..Sun), each a list of hours 0-23. All empty = any time.
    pub schedule: Vec<Vec<u8>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateAudienceInput {
    pub name: String,
    pub rules: AudienceRules,
}

fn unique<T: Eq + std::hash::Hash>(items: impl IntoIterator<Item = T>) -> bool {
    let mut seen = HashSet::new();
    items.into_iter().all(|i| seen.insert(i))
}

fn place_ok(v: &Option<String>) -> bool {
    v.as_deref().map_or(true, |s| !s.trim().is_empty() && s.chars().count() <= 80)
}

impl AudienceRules {
    pub fn validate(&self) -> AppResult<()> {
        ensure(self.geo.len() <= 500, "Too many geo positions (max 500)")?;
        for g in &self.geo {
            ensure(g.country.len() == 2 && g.country.chars().all(|c| c.is_ascii_uppercase()), "Invalid country code")?;
            ensure(place_ok(&g.region) && place_ok(&g.city), "Invalid region or city")?;
            ensure(g.city.is_none() || g.region.is_some(), "A city needs its region")?;
        }
        ensure(unique(self.geo.iter().map(|g| (&g.country, &g.region, &g.city))), "Duplicate geo position")?;
        ensure(unique(self.devices.iter()), "Duplicate device type")?;
        ensure(unique(self.os.values.iter()), "Duplicate operating system")?;
        ensure(unique(self.browsers.values.iter()), "Duplicate browser")?;
        ensure(self.languages.len() <= 200, "Too many languages (max 200)")?;
        for l in &self.languages {
            ensure(l.code.len() == 2 && l.code.chars().all(|c| c.is_ascii_lowercase()), "Invalid language code")?;
        }
        ensure(unique(self.languages.iter().map(|l| &l.code)), "Duplicate language")?;
        ensure(self.schedule.len() == 7, "Schedule must have 7 days")?;
        for day in &self.schedule {
            ensure(day.iter().all(|h| *h < 24) && unique(day.iter()), "Invalid schedule hours")?;
        }
        Ok(())
    }
}

impl CreateAudienceInput {
    pub fn validate(&self) -> AppResult<()> {
        let n = self.name.trim().chars().count();
        ensure((2..=80).contains(&n), "Name must be 2-80 characters")?;
        self.rules.validate()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(json: &str) -> Result<CreateAudienceInput, serde_json::Error> {
        serde_json::from_str(json)
    }

    const OK: &str = r#"{"name":"Mumbai mobile","rules":{"geo":[{"country":"IN","region":"Maharashtra","city":"Mumbai","mode":"include"}],
        "devices":["phone","connected_device"],"os":{"mode":"exclude","values":["ios"]},"browsers":{"mode":"include","values":["chrome","android_webview"]},
        "languages":[{"code":"hi","mode":"include"}],"schedule":[[9,10],[],[],[],[],[],[]]}}"#;

    #[test]
    fn accepts_valid_rules() {
        assert!(parse(OK).unwrap().validate().is_ok());
    }

    #[test]
    fn rejects_unknown_values_and_fields() {
        assert!(parse(&OK.replace("\"phone\"", "\"set_top_box\"")).is_err());
        assert!(parse(&OK.replace("\"mode\":\"exclude\"", "\"mode\":\"maybe\"")).is_err());
        assert!(parse(&OK.replace("\"devices\"", "\"version\":1,\"devices\"")).is_err());
    }

    #[test]
    fn rejects_bad_codes_hours_and_names() {
        assert!(parse(&OK.replace("\"IN\"", "\"India\"")).unwrap().validate().is_err());
        assert!(parse(&OK.replace("[9,10]", "[24]")).unwrap().validate().is_err());
        assert!(parse(&OK.replace("[9,10]", "[9,9]")).unwrap().validate().is_err());
        assert!(parse(&OK.replace("Mumbai mobile", " ")).unwrap().validate().is_err());
        assert!(parse(&OK.replace(",[]]}", "]}")).unwrap().validate().is_err());
    }
}
