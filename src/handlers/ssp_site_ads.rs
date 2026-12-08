//! SSP "By site": the site code, its verification, the live preview and the
//! site-wide ad formats.

use axum::{
    extract::{Path, State},
    Json,
};
use chrono::{NaiveDateTime, Utc};
use serde_json::{json, Value};

use crate::{
    auth::PublisherCtx,
    dto::ssp_site::SiteAdSettingsInput,
    error::{AppError, AppResult},
    helpers::ad_code,
    state::AppState,
};

/// Seconds a publisher waits between two "Verify" clicks for the same site.
const VERIFY_COOLDOWN_SECS: i64 = 10;

type OwnSite = (String, String, Option<NaiveDateTime>);

async fn own_site(state: &AppState, ctx: &PublisherCtx, id: &str) -> AppResult<OwnSite> {
    sqlx::query_as(r#"SELECT domain, url, "lastCheckedAt" FROM publisher_site WHERE id = $1 AND "publisherId" = $2"#)
        .bind(id)
        .bind(&ctx.publisher.id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(AppError::NotFound)
}

/// GET /api/ssp/ad-code: the one snippet for all of this publisher's sites.
pub async fn ad_code(State(state): State<AppState>, ctx: PublisherCtx) -> AppResult<Json<Value>> {
    Ok(Json(json!({
        "snippet": ad_code::snippet(&state.ad_tag_url, &ctx.publisher.id),
        "publisherCode": ad_code::publisher_code(&ctx.publisher.id),
    })))
}

/// POST /api/ssp/sites/:id/verify: looks for the code on the site's home page.
pub async fn verify(State(state): State<AppState>, ctx: PublisherCtx, Path(id): Path<String>) -> AppResult<Json<Value>> {
    let (domain, url, last) = own_site(&state, &ctx, &id).await?;
    let now = Utc::now().naive_utc();
    if last.is_some_and(|t| (now - t).num_seconds() < VERIFY_COOLDOWN_SECS) {
        return Err(AppError::TooManyRequests("Please wait a few seconds before checking again".into()));
    }
    sqlx::query(r#"UPDATE publisher_site SET "lastCheckedAt" = $2 WHERE id = $1"#).bind(&id).bind(now).execute(&state.db).await?;
    let page = match state.site_fetch.fetch(&url).await {
        Ok(page) => page,
        Err(reason) => return Ok(Json(json!({ "verified": false, "message": format!("We couldn't check {domain}: {reason}.") }))),
    };
    let found = ad_code::page_has_code(&page.body, &state.ad_tag_url, &ctx.publisher.id);
    let (status, verified_at): (String, Option<NaiveDateTime>) = sqlx::query_as(
        r#"UPDATE publisher_site
              SET "codeVerifiedAt" = CASE WHEN $2 THEN $3 ELSE "codeVerifiedAt" END,
                  status = CASE WHEN $2 THEN 'READY' WHEN status = 'READY' THEN 'NEEDS_ATTENTION' ELSE status END
            WHERE id = $1
            RETURNING status, "codeVerifiedAt""#,
    )
    .bind(&id)
    .bind(found)
    .bind(now)
    .fetch_one(&state.db)
    .await?;
    let message = if found {
        format!("The Varaads code is on {domain}. Your site is ready.")
    } else {
        format!("We didn't find the Varaads code on {}. Paste it inside <head> on your home page, publish, and try again. If you just added it, your site's cache may take a few minutes.", page.final_url)
    };
    Ok(Json(json!({ "verified": found, "message": message, "status": status, "codeVerifiedAt": verified_at })))
}

/// GET /api/ssp/sites/:id/preview: how the preview should load the site.
/// "frame" loads it directly; "snapshot" is a copy of the home page for sites
/// that refuse to be framed; "unavailable" means the site couldn't be fetched.
pub async fn preview(State(state): State<AppState>, ctx: PublisherCtx, Path(id): Path<String>) -> AppResult<Json<Value>> {
    let (_, url, _) = own_site(&state, &ctx, &id).await?;
    let page = match state.site_fetch.fetch(&url).await {
        Ok(page) => page,
        Err(reason) => return Ok(Json(json!({ "mode": "unavailable", "url": url, "message": reason }))),
    };
    let final_url = page.final_url.to_string();
    if page.frameable && page.final_url.scheme() == "https" {
        return Ok(Json(json!({ "mode": "frame", "url": final_url })));
    }
    Ok(Json(json!({ "mode": "snapshot", "url": final_url, "html": ad_code::with_base_href(&page.body, &final_url) })))
}

/// PUT /api/ssp/sites/:id/ad-settings: "Apply to site".
pub async fn save_settings(
    State(state): State<AppState>,
    ctx: PublisherCtx,
    Path(id): Path<String>,
    Json(input): Json<SiteAdSettingsInput>,
) -> AppResult<Json<Value>> {
    let formats = input.clean()?;
    let row: Option<(bool, Vec<String>)> = sqlx::query_as(
        r#"UPDATE publisher_site SET "autoAds" = $3, "adFormats" = $4
            WHERE id = $1 AND "publisherId" = $2 RETURNING "autoAds", "adFormats""#,
    )
    .bind(&id)
    .bind(&ctx.publisher.id)
    .bind(input.auto_ads)
    .bind(&formats)
    .fetch_optional(&state.db)
    .await?;
    let (auto_ads, ad_formats) = row.ok_or(AppError::NotFound)?;
    Ok(Json(json!({ "autoAds": auto_ads, "adFormats": ad_formats })))
}
