//! Advertising accounts: list, create, switch, make default, rename.
//! One Varaads login can use many accounts; the wallet stays the user's.
//!
//! List and switch take [`SessionCtx`] (DSP sessions only) so they work at the
//! user level, independent of the currently active account.

use axum::{
    extract::{Path, State},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{
    auth::{AdvertiserCtx, SessionCtx},
    error::{AppError, AppResult},
    helpers::{self, advertiser::MemberAccount},
    state::AppState,
};

fn summary(m: &MemberAccount, active: Option<&str>, default: Option<&str>) -> Value {
    let a = &m.advertiser;
    json!({
        "id": a.id,
        "projectName": a.project_name,
        "websiteUrl": a.website_url,
        "role": m.role,
        "status": a.status,
        "createdAt": a.created_at,
        "isActive": active == Some(a.id.as_str()),
        "isDefault": default == Some(a.id.as_str()),
    })
}

async fn default_of(state: &AppState, user_id: &str) -> AppResult<Option<String>> {
    let v: Option<Option<String>> =
        sqlx::query_scalar(r#"SELECT "defaultAdvertiserId" FROM "user" WHERE id = $1"#)
            .bind(user_id)
            .fetch_optional(&state.db)
            .await?;
    Ok(v.flatten())
}

pub async fn list(State(state): State<AppState>, session: SessionCtx) -> AppResult<Json<Value>> {
    session.require_workspace("dsp")?;
    let accounts = helpers::advertiser::list_for_user(&state, &session.user.id).await?;
    let active = helpers::advertiser::resolve_active(&state, &session).await?.map(|(a, _)| a.id);
    let default = default_of(&state, &session.user.id).await?;
    let list: Vec<Value> =
        accounts.iter().map(|m| summary(m, active.as_deref(), default.as_deref())).collect();
    Ok(Json(json!({ "advertisers": list, "activeAdvertiserId": active, "defaultAdvertiserId": default })))
}

#[derive(Debug, Deserialize)]
pub struct CreateInput {
    #[serde(rename = "projectName")]
    pub project_name: String,
    #[serde(rename = "websiteUrl", default)]
    pub website_url: Option<String>,
}

fn clean_website(url: Option<&str>) -> AppResult<Option<String>> {
    let Some(url) = url.map(str::trim).filter(|u| !u.is_empty()) else { return Ok(None) };
    let ok = (url.starts_with("https://") || url.starts_with("http://")) && url.len() <= 300;
    if !ok {
        return Err(AppError::Validation("Website must start with https:// or http://".into()));
    }
    Ok(Some(url.to_string()))
}

/// Adds another advertising account for the signed-in user and switches this
/// sign-in to it. Requires an existing DSP account (AdvertiserCtx), so it
/// can't create a DSP account without registering for it.
pub async fn create(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Json(input): Json<CreateInput>,
) -> AppResult<Json<Value>> {
    let website = clean_website(input.website_url.as_deref())?;
    let new = helpers::advertiser::NewAccount {
        user_id: &ctx.session.user.id,
        session_id: &ctx.session.session_id,
        name: &input.project_name,
        website_url: website.as_deref(),
    };
    let advertiser = helpers::advertiser::create_for_user(&state, new).await?;
    Ok(Json(json!({ "advertiser": advertiser })))
}

/// Switches this sign-in (only) to another account the user may use.
pub async fn activate(
    State(state): State<AppState>,
    session: SessionCtx,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    session.require_workspace("dsp")?;
    let found = helpers::advertiser::find_member(&state, &id, &session.user.id).await?;
    let (advertiser, _) = found.ok_or(AppError::NotFound)?;
    helpers::advertiser::set_session_active(&state, &session, &advertiser.id).await?;
    Ok(Json(json!({ "advertiser": advertiser })))
}

/// Makes the account the one new sign-ins open.
pub async fn make_default(
    State(state): State<AppState>,
    session: SessionCtx,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    session.require_workspace("dsp")?;
    let found = helpers::advertiser::find_member(&state, &id, &session.user.id).await?;
    let (advertiser, _) = found.ok_or(AppError::NotFound)?;
    helpers::advertiser::set_default(&state, &session.user.id, &advertiser.id).await?;
    Ok(Json(json!({ "defaultAdvertiserId": advertiser.id })))
}

#[derive(Debug, Deserialize)]
pub struct RenameInput {
    #[serde(rename = "projectName")]
    pub project_name: String,
}

/// Renames an account (owner or admin only).
pub async fn rename(
    State(state): State<AppState>,
    session: SessionCtx,
    Path(id): Path<String>,
    Json(input): Json<RenameInput>,
) -> AppResult<Json<Value>> {
    session.require_workspace("dsp")?;
    let found = helpers::advertiser::find_member(&state, &id, &session.user.id).await?;
    let (_, role) = found.ok_or(AppError::NotFound)?;
    if role != "OWNER" && role != "ADMIN" {
        return Err(AppError::Forbidden);
    }
    let advertiser = helpers::advertiser::rename(&state, &id, &input.project_name).await?;
    Ok(Json(json!({ "advertiser": advertiser })))
}
