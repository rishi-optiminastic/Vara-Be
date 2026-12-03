//! Advertiser-account management: list/create/activate. Lets the FE drive
//! a Google-Ads-style account switcher on top of a single Vara login.
//!
//! List/activate take [`SessionCtx`] (DSP sessions only) rather than [`AdvertiserCtx`] so they
//! operate at the user-tenant level, independent of any active selection.

use axum::{
    extract::{Path, State},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{
    auth::{AdvertiserCtx, SessionCtx},
    entities::Advertiser,
    error::AppResult,
    helpers,
    state::AppState,
};

pub async fn list(
    State(state): State<AppState>,
    session: SessionCtx,
) -> AppResult<Json<Value>> {
    session.require_workspace("dsp")?;
    let advertisers = helpers::advertiser::list_for_user(&state, &session.user.id).await?;
    let active = current_active_id(&state, &session.user.id).await?;
    Ok(Json(json!({ "advertisers": advertisers, "activeAdvertiserId": active })))
}

#[derive(Debug, Deserialize)]
pub struct CreateInput {
    #[serde(rename = "projectName")]
    pub project_name: String,
}

/// Adds another advertiser project. Requires an existing DSP account, so this
/// can't be used to create a DSP account without registering for it.
pub async fn create(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Json(input): Json<CreateInput>,
) -> AppResult<Json<Advertiser>> {
    let advertiser =
        helpers::advertiser::create_for_user(&state, &ctx.session.user.id, &input.project_name)
            .await?;
    Ok(Json(advertiser))
}

pub async fn activate(
    State(state): State<AppState>,
    session: SessionCtx,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    session.require_workspace("dsp")?;
    // Ownership check first — `set_active` trusts its caller.
    let owned = helpers::advertiser::find_owned(&state, &id, &session.user.id).await?;
    let advertiser = owned.ok_or(crate::error::AppError::NotFound)?;
    helpers::advertiser::set_active(&state, &session.user.id, &advertiser.id).await?;
    Ok(Json(json!({ "advertiser": advertiser })))
}

async fn current_active_id(state: &AppState, user_id: &str) -> AppResult<Option<String>> {
    let v: Option<(Option<String>,)> =
        sqlx::query_as(r#"SELECT "activeAdvertiserId" FROM "user" WHERE id = $1"#)
            .bind(user_id)
            .fetch_optional(&state.db)
            .await?;
    Ok(v.and_then(|(id,)| id))
}
