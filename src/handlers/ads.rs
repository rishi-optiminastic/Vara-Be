//! Ad CRUD for the multi-format ads pipeline. An Ad belongs to an AdGroup
//! (which belongs to a Campaign owned by the advertiser), and pairs a
//! controlled set of Assets through `AdAssetLink` rows. Creation/update
//! happen atomically: the Ad and its full link set are written in one
//! transaction, and `hasMinAssets` is recomputed from the resulting link
//! set so the RTB engine can filter ineligible ads cheaply.

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{
    auth::AdvertiserCtx,
    dto::ad::{AdAssetLinkInput, CreateAdInput, UpdateAdInput},
    entities::{Ad, AdAssetRef, AdWithAssets, Asset},
    enums::{AdType, AssetRole},
    error::{AppError, AppResult},
    helpers::{self, ads::role_allowed},
    state::AppState,
};

#[derive(Debug, Deserialize)]
pub struct ListQuery {
    #[serde(default, rename = "adGroupId")]
    pub ad_group_id: Option<String>,
}

pub async fn list(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Query(q): Query<ListQuery>,
) -> AppResult<Json<Value>> {
    let ad_group_id = q.ad_group_id.ok_or_else(|| {
        AppError::Validation("adGroupId query parameter is required".to_string())
    })?;
    // Ownership check: ad_group → campaign → advertiser.
    let owns: Option<String> = sqlx::query_scalar(
        r#"SELECT ag.id FROM ad_group ag
           JOIN campaign c ON c.id = ag."campaignId"
           WHERE ag.id = $1 AND c."advertiserId" = $2"#,
    )
    .bind(&ad_group_id)
    .bind(&ctx.advertiser.id)
    .fetch_optional(&state.db)
    .await?;
    if owns.is_none() {
        return Err(AppError::NotFound);
    }
    let ads = sqlx::query_as::<_, Ad>(
        r#"SELECT * FROM ad WHERE "adGroupId" = $1 ORDER BY "createdAt" DESC"#,
    )
    .bind(&ad_group_id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(json!({ "ads": ads })))
}

pub async fn get(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let ad = load_owned_ad(&state, &ctx.advertiser.id, &id).await?;
    let assets = load_links_with_assets(&state, &ad.id).await?;
    Ok(Json(json!({ "ad": AdWithAssets { ad, assets } })))
}

pub async fn create(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Json(input): Json<CreateAdInput>,
) -> AppResult<(StatusCode, Json<Value>)> {
    input.validate()?;
    validate_links_against_type(input.r#type, &input.assets)?;

    let mut tx = state.db.begin().await?;
    // Ownership of ad_group via campaign.advertiserId.
    let owns: Option<String> = sqlx::query_scalar(
        r#"SELECT ag.id FROM ad_group ag
           JOIN campaign c ON c.id = ag."campaignId"
           WHERE ag.id = $1 AND c."advertiserId" = $2"#,
    )
    .bind(&input.ad_group_id)
    .bind(&ctx.advertiser.id)
    .fetch_optional(&mut *tx)
    .await?;
    if owns.is_none() {
        return Err(AppError::NotFound);
    }
    // All referenced assets must be owned by the same advertiser. One round
    // trip with ANY($1) covers any number of asset ids.
    let asset_ids: Vec<String> = input.assets.iter().map(|a| a.asset_id.clone()).collect();
    let owned_count: i64 = sqlx::query_scalar(
        r#"SELECT COUNT(*) FROM asset
           WHERE id = ANY($1) AND "advertiserId" = $2 AND status <> 'ARCHIVED'"#,
    )
    .bind(&asset_ids)
    .bind(&ctx.advertiser.id)
    .fetch_one(&mut *tx)
    .await?;
    if owned_count as usize != asset_ids.len() {
        return Err(AppError::Validation(
            "one or more assets are not available".to_string(),
        ));
    }

    let roles: Vec<AssetRole> = input.assets.iter().map(|a| a.role).collect();
    let has_min_assets = helpers::ads::meets_minimum_mix(input.r#type, &roles);
    let traffic_share = input.traffic_share.unwrap_or(100);
    let ad_id = helpers::cuid();

    let ad = sqlx::query_as::<_, Ad>(
        r#"INSERT INTO ad
             (id, "adGroupId", name, "type", status,
              "trafficShare", "clickUrl", "finalUrlSuffix",
              "hasMinAssets", "createdAt", "updatedAt")
           VALUES ($1, $2, $3, $4, 'DRAFT',
                   $5, $6, $7,
                   $8, NOW(), NOW())
           RETURNING *"#,
    )
    .bind(&ad_id)
    .bind(&input.ad_group_id)
    .bind(&input.name)
    .bind(input.r#type)
    .bind(traffic_share)
    .bind(&input.click_url)
    .bind(input.final_url_suffix.as_deref())
    .bind(has_min_assets)
    .fetch_one(&mut *tx)
    .await?;

    insert_links(&mut tx, &ad.id, &input.assets).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "ad": ad }))))
}

pub async fn update(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Path(id): Path<String>,
    Json(input): Json<UpdateAdInput>,
) -> AppResult<Json<Value>> {
    input.validate()?;
    let ad = load_owned_ad(&state, &ctx.advertiser.id, &id).await?;
    if let Some(new_assets) = &input.assets {
        validate_links_against_type(ad.r#type, new_assets)?;
    }

    let mut tx = state.db.begin().await?;
    // Patch the scalar fields first.
    sqlx::query(
        r#"UPDATE ad SET
             name = COALESCE($2, name),
             "clickUrl" = COALESCE($3, "clickUrl"),
             "finalUrlSuffix" = COALESCE($4, "finalUrlSuffix"),
             "trafficShare" = COALESCE($5, "trafficShare"),
             status = COALESCE($6, status),
             "updatedAt" = NOW()
           WHERE id = $1"#,
    )
    .bind(&ad.id)
    .bind(input.name.as_deref())
    .bind(input.click_url.as_deref())
    .bind(input.final_url_suffix.as_deref())
    .bind(input.traffic_share)
    .bind(input.status)
    .execute(&mut *tx)
    .await?;

    if let Some(new_assets) = input.assets {
        // Replace the link set atomically. Ownership-check the new asset ids
        // against the advertiser, recompute hasMinAssets, write.
        let asset_ids: Vec<String> = new_assets.iter().map(|a| a.asset_id.clone()).collect();
        let owned_count: i64 = sqlx::query_scalar(
            r#"SELECT COUNT(*) FROM asset
               WHERE id = ANY($1) AND "advertiserId" = $2 AND status <> 'ARCHIVED'"#,
        )
        .bind(&asset_ids)
        .bind(&ctx.advertiser.id)
        .fetch_one(&mut *tx)
        .await?;
        if owned_count as usize != asset_ids.len() {
            return Err(AppError::Validation(
                "one or more assets are not available".to_string(),
            ));
        }
        sqlx::query(r#"DELETE FROM ad_asset_link WHERE "adId" = $1"#)
            .bind(&ad.id)
            .execute(&mut *tx)
            .await?;
        insert_links(&mut tx, &ad.id, &new_assets).await?;
        let roles: Vec<AssetRole> = new_assets.iter().map(|a| a.role).collect();
        let has_min = helpers::ads::meets_minimum_mix(ad.r#type, &roles);
        sqlx::query(r#"UPDATE ad SET "hasMinAssets" = $2 WHERE id = $1"#)
            .bind(&ad.id)
            .bind(has_min)
            .execute(&mut *tx)
            .await?;
    }

    let updated =
        sqlx::query_as::<_, Ad>(r#"SELECT * FROM ad WHERE id = $1"#).bind(&ad.id).fetch_one(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(json!({ "ad": updated })))
}

pub async fn delete_ad(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let ad = load_owned_ad(&state, &ctx.advertiser.id, &id).await?;
    sqlx::query(r#"DELETE FROM ad WHERE id = $1"#).bind(&ad.id).execute(&state.db).await?;
    Ok(Json(json!({ "ok": true })))
}

// ===== internals =====

async fn load_owned_ad(state: &AppState, advertiser_id: &str, id: &str) -> AppResult<Ad> {
    let row = sqlx::query_as::<_, Ad>(
        r#"SELECT a.* FROM ad a
           JOIN ad_group ag ON ag.id = a."adGroupId"
           JOIN campaign c ON c.id = ag."campaignId"
           WHERE a.id = $1 AND c."advertiserId" = $2"#,
    )
    .bind(id)
    .bind(advertiser_id)
    .fetch_optional(&state.db)
    .await?;
    row.ok_or(AppError::NotFound)
}

async fn load_links_with_assets(state: &AppState, ad_id: &str) -> AppResult<Vec<AdAssetRef>> {
    // Fetch all (link, asset) tuples for this ad in one query — the FE
    // needs both the role/weight and the full asset payload to render the
    // ad detail view.
    let rows = sqlx::query(
        r#"SELECT l.role::text AS role, l.weight AS weight,
                  a.*
           FROM ad_asset_link l
           JOIN asset a ON a.id = l."assetId"
           WHERE l."adId" = $1
           ORDER BY l.role"#,
    )
    .bind(ad_id)
    .fetch_all(&state.db)
    .await?;
    use sqlx::Row;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let role_str: String = r.get("role");
        let role = AssetRole::from_pg(&role_str)
            .map_err(|e| AppError::Internal(format!("decode asset role: {e}")))?;
        let asset = Asset {
            id: r.get("id"),
            advertiser_id: r.get("advertiserId"),
            r#type: r.get("type"),
            status: r.get("status"),
            text_value: r.try_get("textValue").ok(),
            file_url: r.try_get("fileUrl").ok(),
            file_mime_type: r.try_get("fileMimeType").ok(),
            file_bytes: r.try_get("fileBytes").ok(),
            width: r.try_get("width").ok(),
            height: r.try_get("height").ok(),
            duration_ms: r.try_get("durationMs").ok(),
            aspect_ratio: r.try_get("aspectRatio").ok(),
            name: r.try_get("name").ok().flatten(),
            folder_id: r.try_get("folderId").ok().flatten(),
            created_at: r.get("createdAt"),
            updated_at: r.get("updatedAt"),
        };
        out.push(AdAssetRef { role, weight: r.get::<i32, _>("weight"), asset });
    }
    Ok(out)
}

async fn insert_links(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    ad_id: &str,
    links: &[AdAssetLinkInput],
) -> AppResult<()> {
    for link in links {
        sqlx::query(
            r#"INSERT INTO ad_asset_link (id, "adId", "assetId", role, weight)
               VALUES ($1, $2, $3, $4, $5)"#,
        )
        .bind(helpers::cuid())
        .bind(ad_id)
        .bind(&link.asset_id)
        .bind(link.role)
        .bind(link.weight.unwrap_or(1))
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

fn validate_links_against_type(
    ad_type: AdType,
    links: &[AdAssetLinkInput],
) -> AppResult<()> {
    for l in links {
        if !role_allowed(ad_type, l.role) {
            return Err(AppError::Validation(format!(
                "role {:?} is not allowed for ad type {:?}",
                l.role, ad_type
            )));
        }
    }
    Ok(())
}
