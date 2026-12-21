//! Google Ads read-only import endpoints (DSP). The refresh token never leaves
//! the backend; responses only carry account names, ids and import status.

use axum::{
    extract::{Path, Query, State},
    response::Redirect,
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{
    auth::{AdvertiserCtx, SessionCtx},
    error::{AppError, AppResult},
    dto::campaign::validate_budget_inr,
    enums::Vertical,
    google_ads::{accounts, client::GoogleError, copy, crypto, store, sync, GoogleAds},
    helpers::money::inr_to_micros,
    state::AppState,
};

const SETTINGS: &str = "/dashboard/settings/integrations";

fn configured(state: &AppState) -> AppResult<&GoogleAds> {
    state.google_ads.as_deref().ok_or_else(|| {
        AppError::Conflict("Google Ads isn't set up on this server yet.".into())
    })
}

/// `GET /api/integrations/google-ads`: connection and accounts for the settings page.
pub async fn status(State(state): State<AppState>, ctx: AdvertiserCtx) -> AppResult<Json<Value>> {
    let connection: Option<Value> = sqlx::query_scalar(
        r#"SELECT json_build_object('googleEmail', "googleEmail", 'status', status, 'lastError', "lastError",
                                    'connectedAt', "createdAt")
           FROM google_ads_connection WHERE "advertiserId" = $1"#,
    )
    .bind(&ctx.advertiser.id)
    .fetch_optional(&state.db)
    .await?;
    let accounts: Value = sqlx::query_scalar(
        r#"SELECT COALESCE(json_agg(json_build_object('id', a.id, 'customerId', a."customerId", 'name', a.name,
                 'currencyCode', a."currencyCode", 'isTestAccount', a."isTestAccount",
                 'viaManager', a."loginCustomerId" IS NOT NULL, 'importEnabled', a."importEnabled",
                 'lastSyncedAt', a."lastSyncedAt", 'lastSyncError', a."lastSyncError",
                 'campaignCount', (SELECT count(*) FROM google_ads_campaign gc WHERE gc."accountId" = a.id))
               ORDER BY a.name), '[]'::json)
           FROM google_ads_account a JOIN google_ads_connection c ON c.id = a."connectionId"
           WHERE c."advertiserId" = $1"#,
    )
    .bind(&ctx.advertiser.id)
    .fetch_one(&state.db)
    .await?;
    Ok(Json(json!({ "configured": state.google_ads.is_some(), "connection": connection, "accounts": accounts })))
}

/// `POST /api/integrations/google-ads/connect`: the Google consent URL to open.
pub async fn connect(State(state): State<AppState>, ctx: AdvertiserCtx) -> AppResult<Json<Value>> {
    let g = configured(&state)?;
    let fail = || AppError::Internal("couldn't create sign-in state".into());
    let st = crypto::random_token(32).ok_or_else(fail)?;
    let verifier = crypto::random_token(48).ok_or_else(fail)?;
    store::save_state(&state.db, &crypto::sha256_b64(&st), &ctx.advertiser.id, &ctx.session.user.id, &verifier)
        .await?;
    Ok(Json(json!({ "url": g.client.authorize_url(&st, &crypto::sha256_b64(&verifier)) })))
}

#[derive(Deserialize)]
pub struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

fn back(result: &str) -> Redirect {
    Redirect::to(&format!("{SETTINGS}?googleAds={result}"))
}

/// `GET /api/integrations/google-ads/callback`: Google sends the browser here.
pub async fn callback(
    State(state): State<AppState>,
    session: Result<SessionCtx, AppError>,
    Query(q): Query<CallbackQuery>,
) -> AppResult<Redirect> {
    let Ok(session) = session else { return Ok(Redirect::to(SETTINGS)) };
    let Some(g) = state.google_ads.as_deref() else { return Ok(back("error")) };
    let Some(st) = q.state.filter(|s| s.len() <= 128) else { return Ok(back("expired")) };
    // Single use, 10 minutes, and only for the person and advertiser who started it.
    let Some((adv, user, verifier)) = store::take_state(&state.db, &crypto::sha256_b64(&st)).await? else {
        return Ok(back("expired"));
    };
    // The account saved when the connect started, not whichever account is
    // active now (the user may have switched meanwhile). Still a member?
    if user != session.user.id || !crate::helpers::advertiser::still_member(&state, &session, &adv).await? {
        return Ok(back("expired"));
    }
    if q.error.is_some() {
        return Ok(back("denied"));
    }
    let Some(code) = q.code.filter(|c| !c.is_empty() && c.len() <= 512) else { return Ok(back("error")) };
    let tokens = match g.client.exchange_code(&code, &verifier).await {
        Ok(t) => t,
        Err(_) => return Ok(back("error")),
    };
    if !tokens.scope.as_deref().unwrap_or("").split(' ').any(|s| s == crate::google_ads::client::SCOPE) {
        return Ok(back("missing-scope"));
    }
    let Some(refresh) = tokens.refresh_token else { return Ok(back("error")) };
    let enc = g.cipher.encrypt(&refresh, &adv).ok_or_else(|| AppError::Internal("encrypt failed".into()))?;
    let email = tokens.id_token.as_deref().and_then(crate::google_ads::client::email_from_id_token);
    let connection = store::upsert_connection(&state.db, &adv, &user, email.as_deref(), &enc).await?;
    // Finding accounts can fail on its own (e.g. no Google Ads account yet); the
    // connection still stands and the settings page offers "Find accounts" again.
    if let Ok(d) = accounts::discover(&g.client, &tokens.access_token).await {
        store::replace_accounts(&state.db, &connection, &d.accounts).await?;
        store::set_discovery_note(&state.db, &connection, &d.skipped).await?;
    }
    Ok(back("connected"))
}

/// `DELETE /api/integrations/google-ads`: disconnect and remove imported data.
pub async fn disconnect(State(state): State<AppState>, ctx: AdvertiserCtx) -> AppResult<Json<Value>> {
    let enc = store::delete_connection(&state.db, &ctx.advertiser.id).await?;
    if let (Some(enc), Some(g)) = (enc, state.google_ads.as_deref()) {
        if let Some(token) = g.cipher.decrypt(&enc, &ctx.advertiser.id) {
            g.client.revoke(&token).await;
        }
    }
    Ok(Json(json!({ "ok": true })))
}

fn google_error(state_db: &sqlx::PgPool, connection: &str, e: GoogleError) -> impl std::future::Future<Output = AppError> {
    let db = state_db.clone();
    let connection = connection.to_string();
    async move {
        match e {
            GoogleError::Reconnect => {
                let _ = store::mark_needs_reconnect(&db, &connection).await;
                AppError::Conflict(GoogleError::Reconnect.to_string())
            }
            GoogleError::Failed(m) => AppError::BadRequest(m),
        }
    }
}

/// `POST /api/integrations/google-ads/accounts/refresh`: look for accounts again.
pub async fn refresh_accounts(State(state): State<AppState>, ctx: AdvertiserCtx) -> AppResult<Json<Value>> {
    let g = configured(&state)?;
    let conn = store::load_connection(&state.db, &ctx.advertiser.id)
        .await?
        .ok_or_else(|| AppError::Conflict("Connect Google Ads first.".into()))?;
    let Some(refresh) = g.cipher.decrypt(&conn.token_enc, &ctx.advertiser.id) else {
        return Err(google_error(&state.db, &conn.id, GoogleError::Reconnect).await);
    };
    let found = match g.client.access_token(&refresh).await {
        Ok(access) => accounts::discover(&g.client, &access).await,
        Err(e) => Err(e),
    };
    let d = match found {
        Ok(d) => d,
        Err(e) => return Err(google_error(&state.db, &conn.id, e).await),
    };
    store::replace_accounts(&state.db, &conn.id, &d.accounts).await?;
    store::set_discovery_note(&state.db, &conn.id, &d.skipped).await?;
    Ok(Json(json!({ "found": d.accounts.len(), "skipped": d.skipped })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ImportChoice {
    import_enabled: bool,
}

/// `PUT /api/integrations/google-ads/accounts/:id`: include or exclude an account.
pub async fn set_import(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Path(id): Path<String>,
    Json(input): Json<ImportChoice>,
) -> AppResult<Json<Value>> {
    let done = sqlx::query(
        r#"UPDATE google_ads_account a SET "importEnabled" = $3 FROM google_ads_connection c
           WHERE a.id = $1 AND c.id = a."connectionId" AND c."advertiserId" = $2"#,
    )
    .bind(&id)
    .bind(&ctx.advertiser.id)
    .bind(input.import_enabled)
    .execute(&state.db)
    .await?;
    if done.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(Json(json!({ "importEnabled": input.import_enabled })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CopyInput {
    vertical: Vertical,
    budget_inr: f64,
}

/// `POST /api/integrations/google-ads/campaigns/:id/copy`: make a draft Varaads
/// campaign from an imported Google Ads campaign (one-time copy).
pub async fn copy_campaign(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Path(id): Path<String>,
    Json(input): Json<CopyInput>,
) -> AppResult<Json<Value>> {
    validate_budget_inr(input.budget_inr)?;
    let req = copy::CopyRequest { vertical: input.vertical, budget_micros: inr_to_micros(input.budget_inr) };
    Ok(Json(copy::copy(&state, &ctx.advertiser.id, (&id, req)).await?))
}

/// `POST /api/integrations/google-ads/accounts/:id/import`: import now.
pub async fn import_now(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let g = configured(&state)?;
    let owned: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM google_ads_account a JOIN google_ads_connection c ON c.id = a."connectionId"
                          WHERE a.id = $1 AND c."advertiserId" = $2 AND a."importEnabled")"#,
    )
    .bind(&id)
    .bind(&ctx.advertiser.id)
    .fetch_one(&state.db)
    .await?;
    if !owned {
        return Err(AppError::NotFound);
    }
    match sync::import_account(&state.db, g, &id, &ctx.advertiser.id).await? {
        sync::Outcome::Imported { campaigns, ad_groups, ads, assets } => Ok(Json(
            json!({ "campaigns": campaigns, "adGroups": ad_groups, "ads": ads, "assets": assets }),
        )),
        sync::Outcome::Busy => Err(AppError::TooManyRequests(
            "This account was imported less than 2 minutes ago. Try again shortly.".into(),
        )),
        sync::Outcome::Reconnect => Err(AppError::Conflict(GoogleError::Reconnect.to_string())),
        sync::Outcome::Failed(m) => Err(AppError::BadRequest(m)),
    }
}
