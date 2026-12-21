//! Meta Ads read-only import endpoints (DSP). The Meta token never leaves the
//! backend; responses only carry account names, ids and import status.

use axum::{
    extract::{Path, Query, State},
    response::Redirect,
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{
    ads_import::draft::CopyRequest,
    auth::{AdvertiserCtx, SessionCtx},
    dto::campaign::validate_budget_inr,
    enums::Vertical,
    error::{AppError, AppResult},
    google_ads::crypto,
    helpers::money::inr_to_micros,
    meta_ads::{
        accounts, composio,
        client::{MetaError, Via, SCOPE},
        copy,
        store::{self, Pending},
        sync, MetaAds,
    },
    state::AppState,
};

const SETTINGS: &str = "/dashboard/settings/integrations";

fn configured(state: &AppState) -> AppResult<&MetaAds> {
    state.meta_ads.as_deref().ok_or_else(|| AppError::Conflict("Meta Ads isn't set up on this server yet.".into()))
}

/// `GET /api/integrations/meta-ads`: connection and accounts for the settings page.
pub async fn status(State(state): State<AppState>, ctx: AdvertiserCtx) -> AppResult<Json<Value>> {
    let connection: Option<Value> = sqlx::query_scalar(
        r#"SELECT json_build_object('metaUserName', "metaUserName", 'status', status, 'lastError', "lastError",
                                    'connectedAt', "createdAt", 'tokenExpiresAt', "tokenExpiresAt")
           FROM meta_ads_connection WHERE "advertiserId" = $1"#,
    )
    .bind(&ctx.advertiser.id)
    .fetch_optional(&state.db)
    .await?;
    let accounts: Value = sqlx::query_scalar(
        r#"SELECT COALESCE(json_agg(json_build_object('id', a.id, 'accountId', a."accountId", 'name', a.name,
                 'currencyCode', a."currencyCode", 'accountStatus', a."accountStatus", 'businessName', a."businessName",
                 'importEnabled', a."importEnabled", 'lastSyncedAt', a."lastSyncedAt", 'lastSyncError', a."lastSyncError",
                 'campaignCount', (SELECT count(*) FROM meta_ads_campaign mc WHERE mc."accountId" = a.id))
               ORDER BY a.name), '[]'::json)
           FROM meta_ads_account a JOIN meta_ads_connection c ON c.id = a."connectionId"
           WHERE c."advertiserId" = $1"#,
    )
    .bind(&ctx.advertiser.id)
    .fetch_one(&state.db)
    .await?;
    Ok(Json(json!({ "configured": state.meta_ads.is_some(), "connection": connection, "accounts": accounts })))
}

/// `POST /api/integrations/meta-ads/connect`: the login URL to open (Facebook
/// directly, or Composio's login page, which then goes to Facebook).
pub async fn connect(State(state): State<AppState>, ctx: AdvertiserCtx) -> AppResult<Json<Value>> {
    let m = configured(&state)?;
    let st = crypto::random_token(32).ok_or_else(|| AppError::Internal("couldn't create sign-in state".into()))?;
    let mut pending = Pending { advertiser: ctx.advertiser.id.clone(), user: ctx.session.user.id.clone(), composio_account: None };
    let url = match &m.client.via {
        Via::Direct(ep) => ep.authorize_url(&st),
        Via::Composio(c) => {
            let back = format!("{}?state={st}", m.redirect_uri);
            let (url, account) = c.link(&ctx.advertiser.id, &back).await.map_err(|e| AppError::BadRequest(e.to_string()))?;
            pending.composio_account = Some(account);
            url
        }
    };
    store::save_state(&state.db, &crypto::sha256_b64(&st), &pending).await?;
    Ok(Json(json!({ "url": url })))
}

#[derive(Deserialize)]
pub struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
    /// Composio: "success" or "failed".
    status: Option<String>,
}

fn back(result: &str) -> Redirect {
    Redirect::to(&format!("{SETTINGS}?metaAds={result}"))
}

/// `GET /api/integrations/meta-ads/callback`: Facebook (or Composio) sends the browser here.
pub async fn callback(
    State(state): State<AppState>,
    session: Result<SessionCtx, AppError>,
    Query(q): Query<CallbackQuery>,
) -> AppResult<Redirect> {
    let Ok(session) = session else { return Ok(Redirect::to(SETTINGS)) };
    let Some(m) = state.meta_ads.as_deref() else { return Ok(back("error")) };
    let Some(st) = q.state.as_deref().filter(|s| s.len() <= 128) else { return Ok(back("expired")) };
    // Single use, 10 minutes, and only for the person and advertiser who started it.
    let Some(p) = store::take_state(&state.db, &crypto::sha256_b64(st)).await? else {
        return Ok(back("expired"));
    };
    // The account saved when the connect started, not whichever account is
    // active now (the user may have switched meanwhile). Still a member?
    let member = crate::helpers::advertiser::still_member(&state, &session, &p.advertiser).await?;
    if p.user != session.user.id || !member {
        return Ok(back("expired"));
    }
    if q.error.is_some() || q.status.as_deref().is_some_and(|s| s != "success") {
        return Ok(back("denied"));
    }
    let credential = match (&m.client.via, p.composio_account) {
        (Via::Direct(_), _) => {
            let Some(code) = q.code.filter(|c| !c.is_empty() && c.len() <= 1024) else { return Ok(back("error")) };
            let Ok(token) = m.client.exchange_code(&code).await else { return Ok(back("error")) };
            (token.access_token, token.expires_in)
        }
        // The connection id was created by us for this advertiser; Composio must say it's live.
        (Via::Composio(c), Some(account)) => match c.is_active(&account).await {
            Ok(true) => (composio::credential(&account, &p.advertiser), None),
            _ => return Ok(back("error")),
        },
        (Via::Composio(_), None) => return Ok(back("expired")),
    };
    Ok(back(&finish_connect(&state, m, &p.advertiser, (&p.user, credential)).await?))
}

/// Checks ads_read was granted, saves the connection and lists ad accounts.
/// Returns the result word for the settings page.
async fn finish_connect(
    state: &AppState,
    m: &MetaAds,
    adv: &str,
    (user, (credential, expires_in)): (&str, (String, Option<i64>)),
) -> AppResult<String> {
    match m.client.granted(&credential).await {
        Ok(p) if p.iter().any(|x| x == SCOPE) => {}
        Ok(_) => return Ok("missing-scope".into()),
        Err(_) => return Ok("error".into()),
    }
    let enc = m.cipher.encrypt(&credential, adv).ok_or_else(|| AppError::Internal("encrypt failed".into()))?;
    let (meta_id, meta_name) = accounts::me(&m.client, &credential).await;
    let new = store::NewConnection {
        advertiser: adv,
        user,
        meta_user: (meta_id.as_deref(), meta_name.as_deref()),
        token_enc: &enc,
        expires_in,
    };
    let connection = store::upsert_connection(&state.db, new).await?;
    // Listing accounts can fail on its own; the settings page offers "Find accounts" again.
    if let Ok(found) = accounts::discover(&m.client, &credential).await {
        store::replace_accounts(&state.db, &connection, &found).await?;
    }
    Ok("connected".into())
}

/// `DELETE /api/integrations/meta-ads`: disconnect and remove imported data.
pub async fn disconnect(State(state): State<AppState>, ctx: AdvertiserCtx) -> AppResult<Json<Value>> {
    let enc = store::delete_connection(&state.db, &ctx.advertiser.id).await?;
    if let (Some(enc), Some(m)) = (enc, state.meta_ads.as_deref()) {
        if let Some(token) = m.cipher.decrypt(&enc, &ctx.advertiser.id) {
            m.client.revoke(&token).await;
        }
    }
    Ok(Json(json!({ "ok": true })))
}

async fn meta_error(db: &sqlx::PgPool, connection: &str, e: MetaError) -> AppError {
    match e {
        MetaError::Reconnect => {
            let _ = store::mark_needs_reconnect(db, connection).await;
            AppError::Conflict(MetaError::Reconnect.to_string())
        }
        MetaError::Failed(m) => AppError::BadRequest(m),
    }
}

/// `POST /api/integrations/meta-ads/accounts/refresh`: look for ad accounts again.
pub async fn refresh_accounts(State(state): State<AppState>, ctx: AdvertiserCtx) -> AppResult<Json<Value>> {
    let m = configured(&state)?;
    let conn = store::load_connection(&state.db, &ctx.advertiser.id)
        .await?
        .ok_or_else(|| AppError::Conflict("Connect Meta Ads first, or reconnect it.".into()))?;
    let Some(token) = m.cipher.decrypt(&conn.token_enc, &ctx.advertiser.id) else {
        return Err(meta_error(&state.db, &conn.id, MetaError::Reconnect).await);
    };
    let found = match accounts::discover(&m.client, &token).await {
        Ok(f) => f,
        Err(e) => return Err(meta_error(&state.db, &conn.id, e).await),
    };
    store::replace_accounts(&state.db, &conn.id, &found).await?;
    Ok(Json(json!({ "found": found.len() })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ImportChoice {
    import_enabled: bool,
}

/// `PUT /api/integrations/meta-ads/accounts/:id`: include or exclude an account.
pub async fn set_import(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Path(id): Path<String>,
    Json(input): Json<ImportChoice>,
) -> AppResult<Json<Value>> {
    let done = sqlx::query(
        r#"UPDATE meta_ads_account a SET "importEnabled" = $3 FROM meta_ads_connection c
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

/// `POST /api/integrations/meta-ads/accounts/:id/import`: import now.
pub async fn import_now(State(state): State<AppState>, ctx: AdvertiserCtx, Path(id): Path<String>) -> AppResult<Json<Value>> {
    let m = configured(&state)?;
    let owned: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM meta_ads_account a JOIN meta_ads_connection c ON c.id = a."connectionId"
                          WHERE a.id = $1 AND c."advertiserId" = $2 AND a."importEnabled")"#,
    )
    .bind(&id)
    .bind(&ctx.advertiser.id)
    .fetch_one(&state.db)
    .await?;
    if !owned {
        return Err(AppError::NotFound);
    }
    // An expired token is caught before calling Meta.
    if store::load_connection(&state.db, &ctx.advertiser.id).await?.is_none() {
        return Err(AppError::Conflict(MetaError::Reconnect.to_string()));
    }
    match sync::import_account(&state.db, m, &id, &ctx.advertiser.id).await? {
        sync::Outcome::Imported { campaigns, ad_sets, ads } => {
            Ok(Json(json!({ "campaigns": campaigns, "adSets": ad_sets, "ads": ads })))
        }
        sync::Outcome::Busy => {
            Err(AppError::TooManyRequests("This account was imported less than 2 minutes ago. Try again shortly.".into()))
        }
        sync::Outcome::Reconnect => Err(AppError::Conflict(MetaError::Reconnect.to_string())),
        sync::Outcome::Failed(m) => Err(AppError::BadRequest(m)),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CopyInput {
    vertical: Vertical,
    budget_inr: f64,
}

/// `POST /api/integrations/meta-ads/campaigns/:id/copy`: make a draft Varaads
/// campaign from an imported Meta campaign (one-time copy).
pub async fn copy_campaign(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Path(id): Path<String>,
    Json(input): Json<CopyInput>,
) -> AppResult<Json<Value>> {
    validate_budget_inr(input.budget_inr)?;
    let req = CopyRequest { vertical: input.vertical, budget_micros: inr_to_micros(input.budget_inr) };
    Ok(Json(copy::copy(&state, &ctx.advertiser.id, (&id, req)).await?))
}
