//! Fetches and saves the results in stats.rs. A failed part keeps its last good
//! copy and never fails the import; only a lost Google sign-in stops it.

use serde_json::{json, Value};

use super::{
    client::{GResult, GoogleAdsClient, GoogleError},
    stats::{self, Daily, Figures, Keyword, SearchTerm},
};
use crate::error::AppResult;

#[derive(Default)]
pub struct Stats {
    pub daily: Option<Vec<Daily>>,
    pub keywords: Option<Vec<Keyword>>,
    pub terms: Option<Vec<SearchTerm>>,
}

pub struct Scope<'a> {
    pub access: &'a str,
    pub customer: &'a str,
    pub login: Option<&'a str>,
}

/// Runs one search; a Google error other than a lost sign-in becomes None.
async fn part<T>(
    c: &GoogleAdsClient,
    s: &Scope<'_>,
    q: &str,
    parse: fn(&Value) -> Option<T>,
) -> GResult<Option<Vec<T>>> {
    match c.search(s.access, s.customer, s.login, q).await {
        Ok(rows) => Ok(Some(rows.iter().filter_map(parse).collect())),
        Err(GoogleError::Reconnect) => Err(GoogleError::Reconnect),
        Err(GoogleError::Failed(msg)) => {
            tracing::warn!(reason = %msg, "google ads stats query skipped");
            Ok(None)
        }
    }
}

pub async fn fetch(c: &GoogleAdsClient, s: &Scope<'_>) -> GResult<Stats> {
    let today = chrono::Utc::now().date_naive();
    let campaigns = part(c, s, &stats::q_campaign_daily(today), stats::daily).await?;
    let groups = part(c, s, &stats::q_ad_group_daily(today), stats::daily).await?;
    let daily = match (campaigns, groups) {
        (Some(mut a), Some(b)) => {
            // Campaign rows are kept even if a campaign has ad groups, so totals match Google.
            a.iter_mut().for_each(|d| d.ad_group.clear());
            a.extend(b.into_iter().filter(|d| !d.ad_group.is_empty()));
            Some(a)
        }
        _ => None,
    };
    let keywords = part(c, s, stats::Q_KEYWORDS, stats::keyword).await?;
    let terms =
        part(c, s, stats::Q_SEARCH_TERMS, stats::search_term).await?.map(stats::merge_terms);
    Ok(Stats { daily, keywords, terms })
}

type Tx<'a> = sqlx::Transaction<'a, sqlx::Postgres>;

fn m(f: &Figures) -> Value {
    json!({ "i": f.impressions, "k": f.clicks, "cost": f.cost_micros, "conv": f.conversions })
}

fn with(mut base: Value, f: &Figures) -> Value {
    if let (Some(o), Value::Object(extra)) = (base.as_object_mut(), m(f)) {
        o.extend(extra);
    }
    base
}

async fn insert(tx: &mut Tx<'_>, sql: &str, account: &str, rows: Vec<Value>) -> AppResult<()> {
    for chunk in rows.chunks(2000) {
        sqlx::query(sql)
            .bind(account)
            .bind(Value::Array(chunk.to_vec()))
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

const DAILY_SQL: &str = r#"INSERT INTO google_ads_daily_stat ("accountId", date, "campaignGoogleId", "adGroupGoogleId",
    impressions, clicks, "costMicros", conversions)
  SELECT $1, r.date::date, r.c, r.g, r.i, r.k, r.cost, r.conv
  FROM jsonb_to_recordset($2) AS r(date text, c text, g text, i bigint, k bigint, cost bigint, conv double precision)
  ON CONFLICT ("accountId", "campaignGoogleId", "adGroupGoogleId", date) DO NOTHING"#;

const KEYWORD_SQL: &str = r#"INSERT INTO google_ads_keyword_stat ("accountId", "campaignGoogleId", "adGroupGoogleId",
    "criterionId", text, "matchType", status, impressions, clicks, "costMicros", conversions)
  SELECT $1, r.c, r.g, r.id, r.t, r.mt, r.s, r.i, r.k, r.cost, r.conv
  FROM jsonb_to_recordset($2) AS r(c text, g text, id text, t text, mt text, s text, i bigint, k bigint, cost bigint,
                                   conv double precision)
  ON CONFLICT ("accountId", "adGroupGoogleId", "criterionId") DO NOTHING"#;

const TERM_SQL: &str = r#"INSERT INTO google_ads_search_term_stat ("accountId", "campaignGoogleId", "adGroupGoogleId",
    "searchTerm", status, impressions, clicks, "costMicros", conversions)
  SELECT $1, r.c, r.g, r.t, r.s, r.i, r.k, r.cost, r.conv
  FROM jsonb_to_recordset($2) AS r(c text, g text, t text, s text, i bigint, k bigint, cost bigint, conv double precision)
  ON CONFLICT ("accountId", "adGroupGoogleId", "searchTerm") DO NOTHING"#;

async fn clear(tx: &mut Tx<'_>, table: &str, account: &str) -> AppResult<()> {
    sqlx::query(&format!(r#"DELETE FROM {table} WHERE "accountId" = $1"#))
        .bind(account)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Replaces each part that was fetched; parts that failed keep their last copy.
pub async fn replace(tx: &mut Tx<'_>, account: &str, s: &Stats) -> AppResult<()> {
    if let Some(daily) = &s.daily {
        clear(tx, "google_ads_daily_stat", account).await?;
        let rows = daily
            .iter()
            .map(|d| with(json!({ "date": d.date, "c": d.campaign, "g": d.ad_group }), &d.m))
            .collect();
        insert(tx, DAILY_SQL, account, rows).await?;
    }
    if let Some(keywords) = &s.keywords {
        clear(tx, "google_ads_keyword_stat", account).await?;
        let rows = keywords
            .iter()
            .map(|k| {
                with(
                    json!({ "c": k.campaign, "g": k.ad_group, "id": k.criterion, "t": k.text,
                "mt": k.match_type, "s": k.status }),
                    &k.m,
                )
            })
            .collect();
        insert(tx, KEYWORD_SQL, account, rows).await?;
    }
    if let Some(terms) = &s.terms {
        clear(tx, "google_ads_search_term_stat", account).await?;
        let rows = terms
            .iter()
            .map(|t| {
                with(json!({ "c": t.campaign, "g": t.ad_group, "t": t.term, "s": t.status }), &t.m)
            })
            .collect();
        insert(tx, TERM_SQL, account, rows).await?;
    }
    if s.daily.is_some() || s.keywords.is_some() || s.terms.is_some() {
        sqlx::query(r#"UPDATE google_ads_account SET "statsAt" = NOW() WHERE id = $1"#)
            .bind(account)
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}
