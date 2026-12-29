//! SQL behind the tools. Every query starts from the advertiser's own Google or
//! Meta connection ($1), so ids from the model can only reach that account's data.
//! Each returns a JSON array of rows; money is in the account's currency.

use serde_json::Value;
use sqlx::PgPool;

use super::range::Range;
use crate::error::AppResult;

pub const ACCOUNTS: &str = r#"SELECT COALESCE(json_agg(t), '[]'::json) FROM (
  SELECT 'google' AS platform, a.id AS account_id, a.name, a."currencyCode" AS currency, a."timeZone" AS time_zone,
         a."importEnabled" AS import_enabled, a."lastSyncedAt" AS last_synced_at, a."lastSyncError" AS last_sync_error,
         (SELECT MAX(date) FROM google_ads_daily_stat d WHERE d."accountId" = a.id) AS daily_data_through
  FROM google_ads_account a JOIN google_ads_connection n ON n.id = a."connectionId"
  WHERE n."advertiserId" = $1 AND n.status = 'ACTIVE'
  UNION ALL
  SELECT 'meta', a.id, a.name, a."currencyCode", a."timeZone", a."importEnabled", a."lastSyncedAt", a."lastSyncError",
         (SELECT MAX(date) FROM meta_ads_daily_stat d WHERE d."accountId" = a.id)
  FROM meta_ads_account a JOIN meta_ads_connection n ON n.id = a."connectionId"
  WHERE n."advertiserId" = $1 AND n.status = 'ACTIVE'
) t"#;

/// $2..$3 range, $4 account id or NULL, $5 campaign id or NULL.
pub const GOOGLE_CAMPAIGNS: &str = r#"SELECT COALESCE(json_agg(t), '[]'::json) FROM (
  SELECT 'google' AS platform, c.id AS campaign_id, a.id AS account_id, a.name AS account, a."currencyCode" AS currency,
         c.name, c.status, c."channelType" AS type, c."biddingStrategyType" AS bidding,
         ROUND(c."budgetMicros"::numeric / 1000000, 2) AS budget, c."budgetPeriod" AS budget_period,
         c."startDate" AS start_date, c."endDate" AS end_date,
         COALESCE(s.i, 0) AS impressions, COALESCE(s.k, 0) AS clicks,
         ROUND(COALESCE(s.cost, 0) / 1000000, 2) AS cost, ROUND(COALESCE(s.conv, 0)::numeric, 2) AS conversions
  FROM google_ads_campaign c JOIN google_ads_account a ON a.id = c."accountId"
  JOIN google_ads_connection n ON n.id = a."connectionId"
  LEFT JOIN (SELECT "accountId" AS acc, "campaignGoogleId" AS cg, SUM(impressions) AS i, SUM(clicks) AS k,
                    SUM("costMicros") AS cost, SUM(conversions) AS conv
             FROM google_ads_daily_stat WHERE "adGroupGoogleId" = '' AND date BETWEEN $2 AND $3 GROUP BY 1, 2) s
    ON s.acc = c."accountId" AND s.cg = c."googleId"
  WHERE n."advertiserId" = $1 AND ($4::text IS NULL OR a.id = $4) AND ($5::text IS NULL OR c.id = $5)
) t"#;

pub const META_CAMPAIGNS: &str = r#"SELECT COALESCE(json_agg(t), '[]'::json) FROM (
  SELECT 'meta' AS platform, c.id AS campaign_id, a.id AS account_id, a.name AS account, a."currencyCode" AS currency,
         c.name, c.status, c.objective AS type, c."bidStrategy" AS bidding,
         ROUND(c."budgetMicros"::numeric / 1000000, 2) AS budget,
         CASE WHEN c."budgetMicros" IS NULL THEN NULL WHEN c."budgetIsTotal" THEN 'TOTAL' ELSE 'DAILY' END AS budget_period,
         c."startDate" AS start_date, c."endDate" AS end_date,
         COALESCE(s.i, 0) AS impressions, COALESCE(s.k, 0) AS clicks,
         ROUND(COALESCE(s.cost, 0) / 1000000, 2) AS cost, ROUND(COALESCE(s.conv, 0)::numeric, 2) AS conversions
  FROM meta_ads_campaign c JOIN meta_ads_account a ON a.id = c."accountId"
  JOIN meta_ads_connection n ON n.id = a."connectionId"
  LEFT JOIN (SELECT "accountId" AS acc, "campaignMetaId" AS cm, SUM(impressions) AS i, SUM(clicks) AS k,
                    SUM("costMicros") AS cost, SUM(conversions) AS conv
             FROM meta_ads_daily_stat WHERE date BETWEEN $2 AND $3 GROUP BY 1, 2) s
    ON s.acc = c."accountId" AND s.cm = c."metaId"
  WHERE n."advertiserId" = $1 AND ($4::text IS NULL OR a.id = $4) AND ($5::text IS NULL OR c.id = $5)
) t"#;

/// Ad groups of one campaign ($5) with their results in the range.
pub const GOOGLE_GROUPS: &str = r#"SELECT COALESCE(json_agg(t ORDER BY t.cost DESC), '[]'::json) FROM (
  SELECT g.id AS ad_group_id, g.name, g.status, g.type,
         ROUND(g."cpcBidMicros"::numeric / 1000000, 2) AS cpc_bid, ROUND(g."cpmBidMicros"::numeric / 1000000, 2) AS cpm_bid,
         COALESCE(s.i, 0) AS impressions, COALESCE(s.k, 0) AS clicks,
         ROUND(COALESCE(s.cost, 0) / 1000000, 2) AS cost, ROUND(COALESCE(s.conv, 0)::numeric, 2) AS conversions,
         (SELECT COALESCE(json_agg(json_build_object('name', ad.name, 'type', ad.type, 'status', ad.status,
                   'headlines', ad.headlines, 'descriptions', ad.descriptions, 'final_urls', ad."finalUrls")), '[]'::json)
          FROM (SELECT * FROM google_ads_ad WHERE "adGroupId" = g.id LIMIT 20) ad) AS ads
  FROM google_ads_ad_group g JOIN google_ads_campaign c ON c.id = g."campaignId"
  JOIN google_ads_account a ON a.id = c."accountId" JOIN google_ads_connection n ON n.id = a."connectionId"
  LEFT JOIN (SELECT "accountId" AS acc, "adGroupGoogleId" AS ag, SUM(impressions) AS i, SUM(clicks) AS k,
                    SUM("costMicros") AS cost, SUM(conversions) AS conv
             FROM google_ads_daily_stat WHERE "adGroupGoogleId" <> '' AND date BETWEEN $2 AND $3 GROUP BY 1, 2) s
    ON s.acc = c."accountId" AND s.ag = g."googleId"
  WHERE n."advertiserId" = $1 AND ($4::text IS NULL OR a.id = $4) AND c.id = $5
  LIMIT 50
) t"#;

/// Ad sets of one Meta campaign ($5), each with its ads and their results.
pub const META_GROUPS: &str = r#"SELECT COALESCE(json_agg(t ORDER BY t.cost DESC), '[]'::json) FROM (
  SELECT s.id AS ad_set_id, s.name, s.status, s."optimizationGoal" AS optimization_goal, s."billingEvent" AS billing_event,
         ROUND(s."budgetMicros"::numeric / 1000000, 2) AS budget, s.targeting,
         COALESCE(st.i, 0) AS impressions, COALESCE(st.k, 0) AS clicks,
         ROUND(COALESCE(st.cost, 0) / 1000000, 2) AS cost, ROUND(COALESCE(st.conv, 0)::numeric, 2) AS conversions,
         (SELECT COALESCE(json_agg(json_build_object('name', ad.name, 'status', ad.status, 'kind', ad.kind,
                   'headlines', ad.headlines, 'bodies', ad.bodies, 'link', ad."linkUrl", 'cta', ad."ctaType",
                   'impressions', COALESCE(x.i, 0), 'clicks', COALESCE(x.k, 0),
                   'cost', ROUND(COALESCE(x.cost, 0) / 1000000, 2), 'conversions', ROUND(COALESCE(x.conv, 0)::numeric, 2))), '[]'::json)
          FROM (SELECT * FROM meta_ads_ad WHERE "adSetId" = s.id LIMIT 20) ad
          LEFT JOIN (SELECT "adMetaId" AS am, SUM(impressions) AS i, SUM(clicks) AS k, SUM("costMicros") AS cost,
                            SUM(conversions) AS conv
                     FROM meta_ads_daily_stat WHERE "accountId" = c."accountId" AND date BETWEEN $2 AND $3 GROUP BY 1) x
            ON x.am = ad."metaId") AS ads
  FROM meta_ads_ad_set s JOIN meta_ads_campaign c ON c.id = s."campaignId"
  JOIN meta_ads_account a ON a.id = c."accountId" JOIN meta_ads_connection n ON n.id = a."connectionId"
  LEFT JOIN (SELECT "accountId" AS acc, "adSetMetaId" AS asm, SUM(impressions) AS i, SUM(clicks) AS k,
                    SUM("costMicros") AS cost, SUM(conversions) AS conv
             FROM meta_ads_daily_stat WHERE date BETWEEN $2 AND $3 GROUP BY 1, 2) st
    ON st.acc = c."accountId" AND st.asm = s."metaId"
  WHERE n."advertiserId" = $1 AND ($4::text IS NULL OR a.id = $4) AND c.id = $5
  LIMIT 50
) t"#;

/// Day-by-day totals per platform and currency; $4 narrows to one account, $5 to one campaign.
pub const DAILY: &str = r#"SELECT COALESCE(json_agg(t ORDER BY t.date, t.platform), '[]'::json) FROM (
  SELECT d.date, 'google' AS platform, a."currencyCode" AS currency, SUM(d.impressions) AS impressions,
         SUM(d.clicks) AS clicks, ROUND(SUM(d."costMicros") / 1000000, 2) AS cost, ROUND(SUM(d.conversions)::numeric, 2) AS conversions
  FROM google_ads_daily_stat d JOIN google_ads_account a ON a.id = d."accountId"
  JOIN google_ads_connection n ON n.id = a."connectionId"
  WHERE n."advertiserId" = $1 AND d."adGroupGoogleId" = '' AND d.date BETWEEN $2 AND $3
    AND ($4::text IS NULL OR a.id = $4)
    AND ($5::text IS NULL OR EXISTS (SELECT 1 FROM google_ads_campaign c WHERE c.id = $5
                                     AND c."accountId" = d."accountId" AND c."googleId" = d."campaignGoogleId"))
  GROUP BY 1, 2, 3
  UNION ALL
  SELECT d.date, 'meta', a."currencyCode", SUM(d.impressions), SUM(d.clicks),
         ROUND(SUM(d."costMicros") / 1000000, 2), ROUND(SUM(d.conversions)::numeric, 2)
  FROM meta_ads_daily_stat d JOIN meta_ads_account a ON a.id = d."accountId"
  JOIN meta_ads_connection n ON n.id = a."connectionId"
  WHERE n."advertiserId" = $1 AND d.date BETWEEN $2 AND $3
    AND ($4::text IS NULL OR a.id = $4)
    AND ($5::text IS NULL OR EXISTS (SELECT 1 FROM meta_ads_campaign c WHERE c.id = $5
                                     AND c."accountId" = d."accountId" AND c."metaId" = d."campaignMetaId"))
  GROUP BY 1, 2, 3
) t"#;

pub async fn accounts(db: &PgPool, advertiser: &str) -> AppResult<Value> {
    Ok(sqlx::query_scalar(ACCOUNTS).bind(advertiser).fetch_one(db).await?)
}

/// Runs a query shaped ($1 advertiser, $2..$3 range, $4, $5 optional ids).
pub async fn ranged(
    db: &PgPool,
    sql: &str,
    advertiser: &str,
    r: Range,
    ids: (Option<&str>, Option<&str>),
) -> AppResult<Value> {
    Ok(sqlx::query_scalar(sql)
        .bind(advertiser)
        .bind(r.start)
        .bind(r.end)
        .bind(ids.0)
        .bind(ids.1)
        .fetch_one(db)
        .await?)
}
