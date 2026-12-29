//! Results for the assistant and later checks: daily figures per campaign and
//! ad group (last 90 days + today), and 30-day keyword and search-term totals.
//! Three or four extra read-only searches per import.

use chrono::{Duration, NaiveDate};
use serde_json::Value;

use super::rows::{date, float, id, int, text};

pub const DAILY_DAYS: i64 = 90;
/// Search terms kept per import, the most expensive first.
pub const TERM_LIMIT: usize = 5000;

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Figures {
    pub impressions: i64,
    pub clicks: i64,
    pub cost_micros: i64,
    pub conversions: f64,
}

#[derive(Debug, PartialEq)]
pub struct Daily {
    pub date: String,
    pub campaign: String,
    /// Empty for campaign rows.
    pub ad_group: String,
    pub m: Figures,
}

#[derive(Debug, PartialEq)]
pub struct Keyword {
    pub campaign: String,
    pub ad_group: String,
    pub criterion: String,
    pub text: String,
    pub match_type: String,
    pub status: String,
    pub m: Figures,
}

#[derive(Debug, PartialEq)]
pub struct SearchTerm {
    pub campaign: String,
    pub ad_group: String,
    pub term: String,
    pub status: String,
    pub m: Figures,
}

const METRICS: &str =
    "metrics.impressions, metrics.clicks, metrics.cost_micros, metrics.conversions";

fn range(today: NaiveDate) -> String {
    let from = today - Duration::days(DAILY_DAYS);
    format!(
        "segments.date BETWEEN '{}' AND '{}'",
        from.format("%Y-%m-%d"),
        today.format("%Y-%m-%d")
    )
}

pub fn q_campaign_daily(today: NaiveDate) -> String {
    format!(
        "SELECT campaign.id, segments.date, {METRICS} FROM campaign WHERE {} AND campaign.status != 'REMOVED'",
        range(today)
    )
}

pub fn q_ad_group_daily(today: NaiveDate) -> String {
    format!(
        "SELECT campaign.id, ad_group.id, segments.date, {METRICS} FROM ad_group WHERE {} \
AND ad_group.status != 'REMOVED' AND campaign.status != 'REMOVED'",
        range(today)
    )
}

pub const Q_KEYWORDS: &str = "SELECT campaign.id, ad_group.id, ad_group_criterion.criterion_id, \
ad_group_criterion.keyword.text, ad_group_criterion.keyword.match_type, ad_group_criterion.status, \
metrics.impressions, metrics.clicks, metrics.cost_micros, metrics.conversions FROM keyword_view \
WHERE segments.date DURING LAST_30_DAYS AND ad_group_criterion.status != 'REMOVED' LIMIT 10000";

pub const Q_SEARCH_TERMS: &str = "SELECT campaign.id, ad_group.id, search_term_view.search_term, \
search_term_view.status, metrics.impressions, metrics.clicks, metrics.cost_micros, metrics.conversions \
FROM search_term_view WHERE segments.date DURING LAST_30_DAYS ORDER BY metrics.cost_micros DESC LIMIT 5000";

fn figures(row: &Value) -> Figures {
    Figures {
        impressions: int(row, "metrics.impressions").unwrap_or(0),
        clicks: int(row, "metrics.clicks").unwrap_or(0),
        cost_micros: int(row, "metrics.costMicros").unwrap_or(0),
        conversions: float(row, "metrics.conversions"),
    }
}

/// A daily row; ad group rows carry adGroup.id, campaign rows don't.
pub fn daily(row: &Value) -> Option<Daily> {
    let day = date(row, "segments.date")?;
    NaiveDate::parse_from_str(&day, "%Y-%m-%d").ok()?;
    Some(Daily {
        date: day,
        campaign: id(row, "campaign.id")?,
        ad_group: id(row, "adGroup.id").unwrap_or_default(),
        m: figures(row),
    })
}

pub fn keyword(row: &Value) -> Option<Keyword> {
    Some(Keyword {
        campaign: id(row, "campaign.id")?,
        ad_group: id(row, "adGroup.id")?,
        criterion: id(row, "adGroupCriterion.criterionId")?,
        text: text(row, "adGroupCriterion.keyword.text")?,
        match_type: text(row, "adGroupCriterion.keyword.matchType")
            .unwrap_or_else(|| "UNKNOWN".into()),
        status: text(row, "adGroupCriterion.status").unwrap_or_else(|| "UNKNOWN".into()),
        m: figures(row),
    })
}

pub fn search_term(row: &Value) -> Option<SearchTerm> {
    let term = text(row, "searchTermView.searchTerm")?;
    (!term.trim().is_empty()).then_some(())?;
    Some(SearchTerm {
        campaign: id(row, "campaign.id")?,
        ad_group: id(row, "adGroup.id")?,
        term,
        status: text(row, "searchTermView.status").unwrap_or_else(|| "NONE".into()),
        m: figures(row),
    })
}

/// Google can return the same (ad group, term) more than once, e.g. per keyword: add them up.
pub fn merge_terms(terms: Vec<SearchTerm>) -> Vec<SearchTerm> {
    let mut out: Vec<SearchTerm> = Vec::with_capacity(terms.len());
    let mut at: std::collections::HashMap<(String, String), usize> =
        std::collections::HashMap::new();
    for t in terms {
        let key = (t.ad_group.clone(), t.term.to_lowercase());
        if let Some(&i) = at.get(&key) {
            let m = &mut out[i].m;
            m.impressions += t.m.impressions;
            m.clicks += t.m.clicks;
            m.cost_micros += t.m.cost_micros;
            m.conversions += t.m.conversions;
        } else if out.len() < TERM_LIMIT {
            at.insert(key, out.len());
            out.push(t);
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "stats_tests.rs"]
mod tests;
