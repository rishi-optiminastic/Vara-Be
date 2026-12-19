//! Asset library: folders, file uploads stored in Postgres, and serving the
//! uploaded bytes back to the owning advertiser.

use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    http::{header, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::{
    auth::AdvertiserCtx,
    dto::asset_library::{CreateFolderInput, UploadQuery, MAX_IMAGE_BYTES, MAX_UPLOAD_BYTES},
    entities::Asset,
    enums::AssetType,
    error::{AppError, AppResult},
    helpers::{self, media},
    state::AppState,
};

pub async fn list_folders(State(state): State<AppState>, ctx: AdvertiserCtx) -> AppResult<Json<Value>> {
    let rows: Vec<(String, String, i64)> = sqlx::query_as(
        r#"SELECT f.id, f.name, COUNT(a.id) FILTER (WHERE a.status <> 'ARCHIVED')
           FROM asset_folder f LEFT JOIN asset a ON a."folderId" = f.id
           WHERE f."advertiserId" = $1
           GROUP BY f.id ORDER BY lower(f.name)"#,
    )
    .bind(&ctx.advertiser.id)
    .fetch_all(&state.db)
    .await?;
    let folders: Vec<Value> =
        rows.into_iter().map(|(id, name, n)| json!({ "id": id, "name": name, "assetCount": n })).collect();
    Ok(Json(json!({ "folders": folders })))
}

pub async fn create_folder(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Json(input): Json<CreateFolderInput>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let name = input.clean_name()?;
    let taken: Option<String> = sqlx::query_scalar(
        r#"SELECT id FROM asset_folder WHERE "advertiserId" = $1 AND lower(name) = lower($2)"#,
    )
    .bind(&ctx.advertiser.id)
    .bind(&name)
    .fetch_optional(&state.db)
    .await?;
    if taken.is_some() {
        return Err(AppError::Validation("A folder with this name already exists".into()));
    }
    let id = helpers::cuid();
    sqlx::query(
        r#"INSERT INTO asset_folder (id, "advertiserId", name, "createdAt", "updatedAt")
           VALUES ($1, $2, $3, NOW(), NOW())"#,
    )
    .bind(&id)
    .bind(&ctx.advertiser.id)
    .bind(&name)
    .execute(&state.db)
    .await
    .map_err(duplicate_folder)?;
    Ok((StatusCode::CREATED, Json(json!({ "folder": { "id": id, "name": name, "assetCount": 0 } }))))
}

fn duplicate_folder(e: sqlx::Error) -> AppError {
    match &e {
        sqlx::Error::Database(d) if d.is_unique_violation() => {
            AppError::Validation("A folder with this name already exists".into())
        }
        _ => e.into(),
    }
}

struct Upload {
    id: String,
    name: String,
    media: media::Media,
    size: Option<(i32, i32)>,
}

/// `POST /api/assets/upload?folderId=&name=&width=&height=&durationMs=`
/// with the raw file as the body.
pub async fn upload(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Query(q): Query<UploadQuery>,
    body: Bytes,
) -> AppResult<(StatusCode, Json<Value>)> {
    let name = q.clean_name()?;
    let media = check_file(&body)?;
    let folder = q.folder_id.as_deref().filter(|f| !f.is_empty());
    if let Some(folder) = folder {
        let owns: Option<String> =
            sqlx::query_scalar(r#"SELECT id FROM asset_folder WHERE id = $1 AND "advertiserId" = $2"#)
                .bind(folder)
                .bind(&ctx.advertiser.id)
                .fetch_optional(&state.db)
                .await?;
        owns.ok_or_else(|| AppError::Validation("Choose a folder".into()))?;
    }
    let size = media::image_size(media.mime, &body).or_else(|| q.measured_size());
    let up = Upload { id: helpers::cuid(), name, media, size };
    let asset = store(&state, &ctx.advertiser.id, (&q, &up), &body).await?;
    Ok((StatusCode::CREATED, Json(json!({ "asset": asset }))))
}

fn check_file(body: &[u8]) -> AppResult<media::Media> {
    if body.is_empty() {
        return Err(AppError::Validation("The file is empty".into()));
    }
    let media = media::sniff(body).ok_or_else(|| {
        AppError::Validation("Unsupported file. Use PNG, JPG, GIF, WebP, MP4 or WebM".into())
    })?;
    let cap = if media.asset_type == AssetType::Image { MAX_IMAGE_BYTES } else { MAX_UPLOAD_BYTES };
    if body.len() > cap {
        let mb = cap / (1024 * 1024);
        return Err(AppError::Validation(format!("This file is too large (max {mb} MB)")));
    }
    Ok(media)
}

async fn store(state: &AppState, advertiser_id: &str, (q, up): (&UploadQuery, &Upload), body: &[u8]) -> AppResult<Asset> {
    let bytes = i32::try_from(body.len()).map_err(|_| AppError::Validation("This file is too large".into()))?;
    let digest = hex(&Sha256::digest(body));
    let mut tx = state.db.begin().await?;
    let asset = sqlx::query_as::<_, Asset>(
        r#"INSERT INTO asset
             (id, "advertiserId", "type", status, name, "folderId", "fileUrl", "fileMimeType",
              "fileBytes", width, height, "durationMs", "createdAt", "updatedAt")
           VALUES ($1, $2, $3, 'PENDING_REVIEW', $4, $5, $6, $7, $8, $9, $10, $11, NOW(), NOW())
           RETURNING *"#,
    )
    .bind(&up.id)
    .bind(advertiser_id)
    .bind(up.media.asset_type)
    .bind(&up.name)
    .bind(q.folder_id.as_deref().filter(|f| !f.is_empty()))
    .bind(format!("/api/assets/{}/content", up.id))
    .bind(up.media.mime)
    .bind(bytes)
    .bind(up.size.map(|s| s.0))
    .bind(up.size.map(|s| s.1))
    .bind(q.duration().filter(|_| up.media.asset_type == AssetType::Video))
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(r#"INSERT INTO asset_blob ("assetId", data, sha256) VALUES ($1, $2, $3)"#)
        .bind(&up.id)
        .bind(body)
        .bind(&digest)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(asset)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Streams an uploaded file back to the advertiser who owns it. The content
/// type is the one sniffed at upload, and `nosniff` stops browsers guessing.
pub async fn content(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Path(id): Path<String>,
) -> AppResult<Response> {
    let row: Option<(Vec<u8>, Option<String>)> = sqlx::query_as(
        r#"SELECT b.data, a."fileMimeType" FROM asset_blob b JOIN asset a ON a.id = b."assetId"
           WHERE a.id = $1 AND a."advertiserId" = $2"#,
    )
    .bind(&id)
    .bind(&ctx.advertiser.id)
    .fetch_optional(&state.db)
    .await?;
    let (data, mime) = row.ok_or(AppError::NotFound)?;
    Ok(file_response(data, mime))
}

/// A stored file as an inline, sandboxed response. Also used by the admin
/// review queue (audit #29) to show the files of any advertiser's ads.
pub fn file_response(data: Vec<u8>, mime: Option<String>) -> Response {
    let mime = mime.and_then(|m| media::sniff(&data).filter(|s| s.mime == m)).map(|s| s.mime);
    let mime = mime.unwrap_or("application/octet-stream");
    let headers = [
        (header::CONTENT_TYPE, HeaderValue::from_static(mime)),
        (header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=3600")),
        (header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")),
        (header::CONTENT_DISPOSITION, HeaderValue::from_static("inline")),
        (header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'; sandbox")),
    ];
    (headers, data).into_response()
}
