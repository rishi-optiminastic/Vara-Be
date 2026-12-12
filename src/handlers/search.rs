//! Header search with results as you type (audit #36).

use axum::{
    extract::{Query, State},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::Row;

use crate::{auth::AdvertiserCtx, error::AppResult, state::AppState};

/// Results per group. The dropdown shows a few; the full lists have their own pages.
const PER_GROUP: i64 = 5;
/// Longer queries are cut, not rejected: nobody names a campaign 100+ characters.
const MAX_QUERY: usize = 100;

#[derive(Debug, Deserialize)]
pub struct SearchQuery {
    #[serde(default)]
    q: String,
}

/// `%term%` for ILIKE, with `\`, `%` and `_` escaped so they match literally.
pub fn like_pattern(raw: &str) -> Option<String> {
    let term: String = raw.trim().chars().take(MAX_QUERY).collect();
    if term.is_empty() {
        return None;
    }
    let escaped = term.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
    Some(format!("%{escaped}%"))
}

async fn rows(
    state: &AppState,
    sql: &str,
    advertiser: &str,
    pattern: &str,
) -> AppResult<Vec<Value>> {
    let found = sqlx::query(sql)
        .bind(advertiser)
        .bind(pattern)
        .bind(PER_GROUP)
        .fetch_all(&state.db)
        .await?;
    Ok(found
        .into_iter()
        .map(|r| {
            json!({
                "id": r.get::<String, _>("id"),
                "name": r.get::<String, _>("name"),
                "detail": r.get::<String, _>("detail"),
            })
        })
        .collect())
}

const CAMPAIGNS: &str = r#"SELECT id, name, status::text AS detail FROM campaign
    WHERE "advertiserId" = $1 AND name ILIKE $2 ESCAPE '\'
    ORDER BY "updatedAt" DESC LIMIT $3"#;
const AD_GROUPS: &str = r#"SELECT g.id, g.name, c.name AS detail FROM ad_group g
    JOIN campaign c ON c.id = g."campaignId"
    WHERE c."advertiserId" = $1 AND g.name ILIKE $2 ESCAPE '\'
    ORDER BY g."updatedAt" DESC LIMIT $3"#;
const ADS: &str = r#"SELECT cr.id, cr.name, c.name AS detail FROM creative cr
    JOIN campaign c ON c.id = cr."campaignId"
    WHERE c."advertiserId" = $1 AND cr.name ILIKE $2 ESCAPE '\'
    ORDER BY cr."createdAt" DESC LIMIT $3"#;

/// `GET /api/search?q=`: the advertiser's own campaigns, ad groups and ads whose
/// name contains `q` (case-insensitive), a few of each.
pub async fn search(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Query(query): Query<SearchQuery>,
) -> AppResult<Json<Value>> {
    let Some(pattern) = like_pattern(&query.q) else {
        return Ok(Json(json!({ "campaigns": [], "adGroups": [], "ads": [] })));
    };
    let id = &ctx.advertiser.id;
    let (campaigns, ad_groups, ads) = tokio::try_join!(
        rows(&state, CAMPAIGNS, id, &pattern),
        rows(&state, AD_GROUPS, id, &pattern),
        rows(&state, ADS, id, &pattern),
    )?;
    Ok(Json(json!({ "campaigns": campaigns, "adGroups": ad_groups, "ads": ads })))
}

#[cfg(test)]
mod tests {
    use super::like_pattern;

    #[test]
    fn blank_means_no_search() {
        assert_eq!(like_pattern("   "), None);
    }

    #[test]
    fn wraps_trims_and_escapes_wildcards() {
        assert_eq!(like_pattern("  Diwali ").as_deref(), Some("%Diwali%"));
        assert_eq!(like_pattern("50%_off\\").as_deref(), Some("%50\\%\\_off\\\\%"));
    }

    #[test]
    fn cuts_very_long_queries() {
        assert_eq!(like_pattern(&"a".repeat(500)).unwrap().len(), 102);
    }
}
