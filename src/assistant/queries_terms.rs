//! Google search terms and keywords (last 30 days). Same rule as queries.rs:
//! every row is reached through the advertiser's own Google connection ($1).

use serde_json::Value;
use sqlx::PgPool;

use crate::error::AppResult;

/// What a list can be sorted by; the column is chosen here, never by the model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Sort {
    Cost,
    Clicks,
    Impressions,
    Conversions,
}

impl Sort {
    pub fn parse(s: Option<&str>) -> Result<Self, String> {
        match s.unwrap_or("cost") {
            "cost" => Ok(Self::Cost),
            "clicks" => Ok(Self::Clicks),
            "impressions" => Ok(Self::Impressions),
            "conversions" => Ok(Self::Conversions),
            other => Err(format!(
                "sort_by can't be {other:?}: use cost, clicks, impressions or conversions"
            )),
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Cost => "cost",
            Self::Clicks => "clicks",
            Self::Impressions => "impressions",
            Self::Conversions => "conversions",
        }
    }
}

pub struct Filter<'a> {
    pub account: Option<&'a str>,
    pub campaign: Option<&'a str>,
    pub without_conversions: bool,
    pub sort: Sort,
    pub limit: i64,
}

const TERMS: &str = r#"SELECT COALESCE(json_agg(t ORDER BY t.{sort} DESC), '[]'::json) FROM (
  SELECT s."searchTerm" AS search_term, s.status, c.id AS campaign_id, c.name AS campaign, g.name AS ad_group,
         a."currencyCode" AS currency, s.impressions, s.clicks,
         ROUND(s."costMicros"::numeric / 1000000, 2) AS cost, ROUND(s.conversions::numeric, 2) AS conversions
  FROM google_ads_search_term_stat s JOIN google_ads_account a ON a.id = s."accountId"
  JOIN google_ads_connection n ON n.id = a."connectionId"
  LEFT JOIN google_ads_campaign c ON c."accountId" = s."accountId" AND c."googleId" = s."campaignGoogleId"
  LEFT JOIN google_ads_ad_group g ON g."campaignId" = c.id AND g."googleId" = s."adGroupGoogleId"
  WHERE n."advertiserId" = $1 AND ($2::text IS NULL OR a.id = $2) AND ($3::text IS NULL OR c.id = $3)
    AND (NOT $4 OR s.conversions = 0)
  ORDER BY {sort} DESC LIMIT $5
) t"#;

const KEYWORDS: &str = r#"SELECT COALESCE(json_agg(t ORDER BY t.{sort} DESC), '[]'::json) FROM (
  SELECT k.text AS keyword, k."matchType" AS match_type, k.status, c.id AS campaign_id, c.name AS campaign,
         g.name AS ad_group, a."currencyCode" AS currency, k.impressions, k.clicks,
         ROUND(k."costMicros"::numeric / 1000000, 2) AS cost, ROUND(k.conversions::numeric, 2) AS conversions
  FROM google_ads_keyword_stat k JOIN google_ads_account a ON a.id = k."accountId"
  JOIN google_ads_connection n ON n.id = a."connectionId"
  LEFT JOIN google_ads_campaign c ON c."accountId" = k."accountId" AND c."googleId" = k."campaignGoogleId"
  LEFT JOIN google_ads_ad_group g ON g."campaignId" = c.id AND g."googleId" = k."adGroupGoogleId"
  WHERE n."advertiserId" = $1 AND ($2::text IS NULL OR a.id = $2) AND ($3::text IS NULL OR c.id = $3)
    AND (NOT $4 OR k.conversions = 0)
  ORDER BY {sort} DESC LIMIT $5
) t"#;

fn sql(template: &str, sort: Sort) -> String {
    let col = match sort {
        Sort::Cost => "cost",
        Sort::Clicks => "clicks",
        Sort::Impressions => "impressions",
        Sort::Conversions => "conversions",
    };
    template.replace("{sort}", col)
}

async fn run(db: &PgPool, template: &str, advertiser: &str, f: &Filter<'_>) -> AppResult<Value> {
    Ok(sqlx::query_scalar(&sql(template, f.sort))
        .bind(advertiser)
        .bind(f.account)
        .bind(f.campaign)
        .bind(f.without_conversions)
        .bind(f.limit)
        .fetch_one(db)
        .await?)
}

pub async fn search_terms(db: &PgPool, advertiser: &str, f: &Filter<'_>) -> AppResult<Value> {
    run(db, TERMS, advertiser, f).await
}

pub async fn keywords(db: &PgPool, advertiser: &str, f: &Filter<'_>) -> AppResult<Value> {
    run(db, KEYWORDS, advertiser, f).await
}
