use chrono::{Duration, Utc};
use sqlx::Row;

use crate::{
    entities::{
        EarningWithPlacement, EarningsAggregate, Payout, PayoutPageData, PlacementBrief,
        PublisherEarning, PublisherStatement, PublisherWallet,
    },
    error::AppResult,
    helpers,
    state::AppState,
};

pub const PAYOUT_NETWORK_FEE_USDC_CENTS: i32 = 50;

pub async fn get_or_create(state: &AppState, publisher_id: &str) -> AppResult<PublisherWallet> {
    if let Some(existing) = sqlx::query_as::<_, PublisherWallet>(
        r#"SELECT * FROM publisher_wallet WHERE "publisherId" = $1"#,
    )
    .bind(publisher_id)
    .fetch_optional(&state.db)
    .await?
    {
        return Ok(existing);
    }
    let id = helpers::cuid();
    let row = sqlx::query_as::<_, PublisherWallet>(
        r#"INSERT INTO publisher_wallet (id, "publisherId", "createdAt", "updatedAt")
           VALUES ($1, $2, NOW(), NOW()) RETURNING *"#,
    )
    .bind(&id)
    .bind(publisher_id)
    .fetch_one(&state.db)
    .await?;
    Ok(row)
}

pub async fn load_page_data(state: &AppState, publisher_id: &str) -> AppResult<PayoutPageData> {
    let wallet = get_or_create(state, publisher_id).await?;
    let since = (Utc::now() - Duration::days(30)).date_naive();

    let earnings = sqlx::query_as::<_, PublisherEarning>(
        r#"SELECT * FROM publisher_earning
           WHERE "publisherWalletId" = $1
           ORDER BY "date" DESC LIMIT 25"#,
    )
    .bind(&wallet.id)
    .fetch_all(&state.db)
    .await?;

    let placement_ids: Vec<String> =
        earnings.iter().filter_map(|e| e.placement_id.clone()).collect();
    let placements = if placement_ids.is_empty() {
        Vec::new()
    } else {
        sqlx::query_as::<_, PlacementBrief>(
            r#"SELECT id, name, format FROM placement WHERE id = ANY($1)"#,
        )
        .bind(&placement_ids)
        .fetch_all(&state.db)
        .await?
    };

    let earnings: Vec<EarningWithPlacement> = earnings
        .into_iter()
        .map(|e| {
            let placement = e
                .placement_id
                .as_ref()
                .and_then(|pid| placements.iter().find(|p| &p.id == pid).cloned());
            EarningWithPlacement { earning: e, placement }
        })
        .collect();

    let statements = sqlx::query_as::<_, PublisherStatement>(
        r#"SELECT * FROM publisher_statement
           WHERE "publisherWalletId" = $1
           ORDER BY "periodStart" DESC LIMIT 12"#,
    )
    .bind(&wallet.id)
    .fetch_all(&state.db)
    .await?;

    let payouts = sqlx::query_as::<_, Payout>(
        r#"SELECT * FROM payout
           WHERE "publisherWalletId" = $1
           ORDER BY "initiatedAt" DESC LIMIT 25"#,
    )
    .bind(&wallet.id)
    .fetch_all(&state.db)
    .await?;

    let agg_row = sqlx::query(
        r#"SELECT
            COALESCE(SUM("grossUsdcCents"), 0)::bigint AS gross,
            COALESCE(SUM("netUsdcCents"), 0)::bigint AS net,
            COALESCE(SUM(impressions), 0)::bigint AS impressions,
            COALESCE(SUM(clicks), 0)::bigint AS clicks
           FROM publisher_earning
           WHERE "publisherWalletId" = $1 AND "date" >= $2"#,
    )
    .bind(&wallet.id)
    .bind(since)
    .fetch_one(&state.db)
    .await?;

    let earnings_30d = EarningsAggregate {
        gross_usdc_cents: agg_row.try_get::<i64, _>("gross").unwrap_or(0),
        net_usdc_cents: agg_row.try_get::<i64, _>("net").unwrap_or(0),
        impressions: agg_row.try_get::<i64, _>("impressions").unwrap_or(0),
        clicks: agg_row.try_get::<i64, _>("clicks").unwrap_or(0),
    };

    Ok(PayoutPageData { wallet, earnings, statements, payouts, earnings_30d })
}
