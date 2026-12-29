//! The read-only tools the model can call. The advertiser always comes from the
//! signed-in request, never from the model; a bad argument returns a message the
//! model can read and correct.

use chrono::NaiveDate;
use serde_json::{json, Map, Value};
use sqlx::PgPool;

use super::{
    queries as q,
    queries_terms::{self as terms, Filter, Sort},
    range::{self, Range},
};

/// A result longer than this is refused, so one call can't flood the model.
const MAX_RESULT_CHARS: usize = 60_000;

pub struct Ctx<'a> {
    pub db: &'a PgPool,
    pub advertiser: &'a str,
    pub today: NaiveDate,
}

fn s<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty())
}

fn limit(args: &Value, default: i64, max: i64) -> i64 {
    args.get("limit").and_then(Value::as_i64).unwrap_or(default).clamp(1, max)
}

fn dates(args: &Value, today: NaiveDate) -> Result<Range, String> {
    range::resolve(s(args, "start_date"), s(args, "end_date"), today)
}

fn num(row: &Value, key: &str) -> f64 {
    row.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

fn ratio(a: f64, b: f64, scale: f64) -> Value {
    if b > 0.0 {
        json!(((a / b) * scale * 100.0).round() / 100.0)
    } else {
        Value::Null
    }
}

/// Adds CTR (%), cost per click and cost per conversion to a row with totals.
pub fn derive(row: &mut Value) {
    let (i, k, cost, conv) =
        (num(row, "impressions"), num(row, "clicks"), num(row, "cost"), num(row, "conversions"));
    if let Some(o) = row.as_object_mut() {
        o.insert("ctr_percent".into(), ratio(k, i, 100.0));
        o.insert("cpc".into(), ratio(cost, k, 1.0));
        o.insert("cost_per_conversion".into(), ratio(cost, conv, 1.0));
    }
}

fn rows(v: Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a,
        _ => vec![],
    }
}

fn range_json(r: Range) -> Value {
    json!({ "start_date": r.start.to_string(), "end_date": r.end.to_string() })
}

async fn campaigns(
    c: &Ctx<'_>,
    args: &Value,
    r: Range,
    campaign: Option<&str>,
) -> Result<Vec<Value>, String> {
    let platform = s(args, "platform").unwrap_or("all");
    if !matches!(platform, "all" | "google" | "meta") {
        return Err("platform must be google, meta or all".into());
    }
    let ids = (s(args, "account_id"), campaign);
    let mut out = vec![];
    if platform != "meta" {
        out.extend(rows(
            q::ranged(c.db, q::GOOGLE_CAMPAIGNS, c.advertiser, r, ids).await.map_err(db_err)?,
        ));
    }
    if platform != "google" {
        out.extend(rows(
            q::ranged(c.db, q::META_CAMPAIGNS, c.advertiser, r, ids).await.map_err(db_err)?,
        ));
    }
    out.iter_mut().for_each(derive);
    Ok(out)
}

fn db_err(e: crate::error::AppError) -> String {
    tracing::warn!(error = %e, "assistant tool query failed");
    "The data couldn't be read just now. Try again.".into()
}

async fn list_campaigns(c: &Ctx<'_>, args: &Value) -> Result<Value, String> {
    let r = dates(args, c.today)?;
    let sort = Sort::parse(s(args, "sort_by"))?;
    let mut all = campaigns(c, args, r, None).await?;
    let total = all.len();
    all.sort_by(|a, b| num(b, sort.key()).total_cmp(&num(a, sort.key())));
    all.truncate(limit(args, 20, 50) as usize);
    Ok(json!({ "range": range_json(r), "total_campaigns": total, "campaigns": all }))
}

async fn get_campaign(c: &Ctx<'_>, args: &Value) -> Result<Value, String> {
    let id = s(args, "campaign_id").ok_or("campaign_id is required")?;
    let r = dates(args, c.today)?;
    let found = campaigns(c, &json!({}), r, Some(id)).await?;
    let Some(campaign) = found.into_iter().next() else {
        return Err(
            "No campaign with that campaign_id in this ad account. Use list_campaigns to find ids."
                .into(),
        );
    };
    let google = campaign.get("platform").and_then(Value::as_str) == Some("google");
    let (sql, key) =
        if google { (q::GOOGLE_GROUPS, "ad_groups") } else { (q::META_GROUPS, "ad_sets") };
    let mut groups =
        rows(q::ranged(c.db, sql, c.advertiser, r, (None, Some(id))).await.map_err(db_err)?);
    groups.iter_mut().for_each(derive);
    Ok(json!({ "range": range_json(r), "campaign": campaign, key: groups }))
}

async fn daily_metrics(c: &Ctx<'_>, args: &Value) -> Result<Value, String> {
    let r = dates(args, c.today)?;
    let ids = (s(args, "account_id"), s(args, "campaign_id"));
    let mut days = rows(q::ranged(c.db, q::DAILY, c.advertiser, r, ids).await.map_err(db_err)?);
    days.iter_mut().for_each(derive);
    Ok(json!({ "range": range_json(r), "days": days }))
}

async fn google_list(c: &Ctx<'_>, args: &Value, keywords: bool) -> Result<Value, String> {
    let f = Filter {
        account: s(args, "account_id"),
        campaign: s(args, "campaign_id"),
        without_conversions: args
            .get("only_without_conversions")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        sort: Sort::parse(s(args, "sort_by"))?,
        limit: limit(args, 25, 100),
    };
    let found = if keywords {
        terms::keywords(c.db, c.advertiser, &f).await
    } else {
        terms::search_terms(c.db, c.advertiser, &f).await
    };
    let mut list = rows(found.map_err(db_err)?);
    list.iter_mut().for_each(derive);
    let key = if keywords { "keywords" } else { "search_terms" };
    Ok(json!({ "period": "last 30 days", key: list }))
}

/// Runs one tool. Err is a message for the model, not a server failure.
pub async fn run(c: &Ctx<'_>, name: &str, args: &Value) -> Result<Value, String> {
    let out = match name {
        "list_ad_accounts" => {
            q::accounts(c.db, c.advertiser).await.map(|a| json!({ "accounts": a })).map_err(db_err)
        }
        "list_campaigns" => list_campaigns(c, args).await,
        "get_campaign" => get_campaign(c, args).await,
        "daily_metrics" => daily_metrics(c, args).await,
        "search_terms" => google_list(c, args, false).await,
        "keywords" => google_list(c, args, true).await,
        other => Err(format!("There is no tool named {other}")),
    }?;
    if out.to_string().len() > MAX_RESULT_CHARS {
        return Err("That result is too large. Narrow it with a shorter range, an account_id, a campaign_id or a lower limit.".into());
    }
    Ok(out)
}

fn tool(name: &str, description: &str, props: Value, required: &[&str]) -> Value {
    let mut params = Map::new();
    params.insert("type".into(), json!("object"));
    params.insert("properties".into(), props);
    params.insert("required".into(), json!(required));
    params.insert("additionalProperties".into(), json!(false));
    json!({ "type": "function", "function": { "name": name, "description": description, "parameters": params } })
}

#[path = "tools_defs.rs"]
mod defs;
pub use defs::definitions;

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "tools_tests.rs"]
mod tests;
