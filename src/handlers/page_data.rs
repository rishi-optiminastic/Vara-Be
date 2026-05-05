use axum::{extract::{Query, State}, Json};
use chrono::{Duration, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::Row;

use crate::{
    auth::{AdvertiserCtx, PublisherCtx},
    entities::{Campaign, Payout, Placement, PublisherEarning, PublisherWallet, Targeting, Wallet},
    error::AppResult,
    helpers::{publisher_wallet, wallet as wallet_helpers},
    state::AppState,
};

#[derive(Deserialize)]
pub struct RangeQuery {
    #[serde(default)]
    pub range: Option<i64>,
}

/// DSP dashboard summary — replaces the inline prisma calls in
/// `app/dashboard/page.tsx`.
pub async fn dsp_dashboard(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Query(q): Query<RangeQuery>,
) -> AppResult<Json<Value>> {
    let days = q.range.unwrap_or(7).clamp(1, 365);
    let since = (Utc::now() - Duration::days(days)).date_naive();

    let agg = sqlx::query(
        r#"SELECT
            COALESCE(SUM(m."spendUsdCents"), 0)::bigint AS spend,
            COALESCE(SUM(m.impressions), 0)::bigint AS impressions,
            COALESCE(SUM(m.clicks), 0)::bigint AS clicks,
            COALESCE(SUM(m."walletConnects"), 0)::bigint AS wallet_connects
           FROM metric_daily m
           JOIN campaign c ON c.id = m."campaignId"
           WHERE c."advertiserId" = $1 AND m."date" >= $2"#,
    )
    .bind(&ctx.advertiser.id)
    .bind(since)
    .fetch_one(&state.db)
    .await?;

    let active_count: i64 = sqlx::query_scalar(
        r#"SELECT COUNT(*) FROM campaign WHERE "advertiserId" = $1 AND status = 'ACTIVE'"#,
    )
    .bind(&ctx.advertiser.id)
    .fetch_one(&state.db)
    .await?;

    let recent = sqlx::query_as::<_, Campaign>(
        r#"SELECT * FROM campaign WHERE "advertiserId" = $1 ORDER BY "updatedAt" DESC LIMIT 5"#,
    )
    .bind(&ctx.advertiser.id)
    .fetch_all(&state.db)
    .await?;

    // Attach targeting per recent campaign
    let ids: Vec<String> = recent.iter().map(|c| c.id.clone()).collect();
    let targetings = if ids.is_empty() {
        Vec::new()
    } else {
        sqlx::query_as::<_, Targeting>(
            r#"SELECT * FROM targeting WHERE "campaignId" = ANY($1)"#,
        )
        .bind(&ids)
        .fetch_all(&state.db)
        .await?
    };
    let recent_payload: Vec<Value> = recent
        .into_iter()
        .map(|c| {
            let t = targetings.iter().find(|t| t.campaign_id == c.id);
            let mut v = serde_json::to_value(&c).unwrap_or(Value::Null);
            if let Some(obj) = v.as_object_mut() {
                obj.insert("targeting".into(), serde_json::to_value(t).unwrap_or(Value::Null));
            }
            v
        })
        .collect();

    Ok(Json(json!({
        "advertiser": ctx.advertiser,
        "agg": {
            "spendUsdCents": agg.try_get::<i64, _>("spend").unwrap_or(0),
            "impressions": agg.try_get::<i64, _>("impressions").unwrap_or(0),
            "clicks": agg.try_get::<i64, _>("clicks").unwrap_or(0),
            "walletConnects": agg.try_get::<i64, _>("wallet_connects").unwrap_or(0),
        },
        "activeCount": active_count,
        "recent": recent_payload,
    })))
}

/// Wallet page data — used by `app/dashboard/wallet/page.tsx`.
pub async fn dsp_wallet_page(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
) -> AppResult<Json<Value>> {
    let data = wallet_helpers::load_page_data(&state, &ctx.advertiser.id).await?;
    Ok(Json(json!({
        "wallet": data.wallet,
        "transactions": data.transactions,
        "depositAddress": state.config.wallet_deposit_receiver_sepolia,
    })))
}

/// SSP dashboard summary — replaces the inline prisma calls in
/// `app/ssp/dashboard/page.tsx`.
pub async fn ssp_dashboard(
    State(state): State<AppState>,
    ctx: PublisherCtx,
) -> AppResult<Json<Value>> {
    let wallet = publisher_wallet::get_or_create(&state, &ctx.publisher.id).await?;
    let since = (Utc::now() - Duration::days(30)).date_naive();

    let placements = sqlx::query_as::<_, Placement>(
        r#"SELECT * FROM placement WHERE "publisherId" = $1 ORDER BY "createdAt" DESC LIMIT 5"#,
    )
    .bind(&ctx.publisher.id)
    .fetch_all(&state.db)
    .await?;

    let recent_payouts = sqlx::query_as::<_, Payout>(
        r#"SELECT * FROM payout WHERE "publisherWalletId" = $1 ORDER BY "initiatedAt" DESC LIMIT 4"#,
    )
    .bind(&wallet.id)
    .fetch_all(&state.db)
    .await?;

    let agg = sqlx::query(
        r#"SELECT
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

    Ok(Json(json!({
        "publisher": ctx.publisher,
        "wallet": wallet,
        "placements": placements,
        "recentPayouts": recent_payouts,
        "earnings30d": {
            "netUsdcCents": agg.try_get::<i64, _>("net").unwrap_or(0),
            "impressions": agg.try_get::<i64, _>("impressions").unwrap_or(0),
            "clicks": agg.try_get::<i64, _>("clicks").unwrap_or(0),
        },
    })))
}

/// SSP payouts page data — replaces inline prisma calls in
/// `app/ssp/dashboard/payouts/page.tsx`.
pub async fn ssp_payouts_page(
    State(state): State<AppState>,
    ctx: PublisherCtx,
) -> AppResult<Json<Value>> {
    let data = publisher_wallet::load_page_data(&state, &ctx.publisher.id).await?;
    Ok(Json(json!({
        "wallet": data.wallet,
        "earnings": data.earnings,
        "statements": data.statements,
        "payouts": data.payouts,
        "earnings30d": data.earnings_30d,
    })))
}

/// Single statement detail — replaces `app/ssp/dashboard/payouts/[id]/page.tsx`.
#[derive(Deserialize)]
pub struct StatementPath {
    pub id: String,
}

pub async fn ssp_statement_detail(
    State(state): State<AppState>,
    ctx: PublisherCtx,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> AppResult<Json<Value>> {
    let wallet = publisher_wallet::get_or_create(&state, &ctx.publisher.id).await?;
    let statement: Option<crate::entities::PublisherStatement> = sqlx::query_as(
        r#"SELECT * FROM publisher_statement WHERE id = $1 AND "publisherWalletId" = $2"#,
    )
    .bind(&id)
    .bind(&wallet.id)
    .fetch_optional(&state.db)
    .await?;
    let Some(statement) = statement else {
        return Err(crate::error::AppError::NotFound);
    };
    let earnings = sqlx::query_as::<_, PublisherEarning>(
        r#"SELECT * FROM publisher_earning WHERE "statementId" = $1 ORDER BY "date" DESC"#,
    )
    .bind(&statement.id)
    .fetch_all(&state.db)
    .await?;
    let payouts = sqlx::query_as::<_, Payout>(
        r#"SELECT * FROM payout WHERE "statementId" = $1 ORDER BY "initiatedAt" DESC"#,
    )
    .bind(&statement.id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(json!({
        "statement": statement,
        "earnings": earnings,
        "payouts": payouts,
    })))
}

/// Lightweight `/api/me` endpoint that returns the session + advertiser/publisher
/// context (for a frontend client to bootstrap).
pub async fn me_dsp(
    _: State<AppState>,
    ctx: AdvertiserCtx,
) -> AppResult<Json<Value>> {
    Ok(Json(json!({
        "user": ctx.session.user,
        "advertiser": ctx.advertiser,
    })))
}

pub async fn me_ssp(
    _: State<AppState>,
    ctx: PublisherCtx,
) -> AppResult<Json<Value>> {
    Ok(Json(json!({
        "user": ctx.session.user,
        "publisher": ctx.publisher,
    })))
}

#[allow(dead_code)]
fn _unused(_: Wallet, _: PublisherWallet) {}
