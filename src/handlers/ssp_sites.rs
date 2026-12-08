//! SSP "Sites": the websites a publisher shows ads on.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde_json::{json, Value};
use sqlx::{Postgres, Transaction};

use crate::{
    auth::PublisherCtx,
    dto::ssp_site::AddSiteInput,
    error::{AppError, AppResult},
    helpers,
    state::AppState,
};

type SiteRow = (String, String, String, String, chrono::NaiveDateTime);

fn site_json((id, domain, url, status, created_at): SiteRow) -> Value {
    json!({ "id": id, "domain": domain, "url": url, "status": status, "createdAt": created_at })
}

pub async fn list(State(state): State<AppState>, ctx: PublisherCtx) -> AppResult<Json<Value>> {
    let rows: Vec<SiteRow> = sqlx::query_as(
        r#"SELECT id, domain, url, status, "createdAt" FROM publisher_site
           WHERE "publisherId" = $1 ORDER BY "createdAt" DESC"#,
    )
    .bind(&ctx.publisher.id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(json!({ "sites": rows.into_iter().map(site_json).collect::<Vec<_>>() })))
}

/// Inserts a site; `None` when the publisher already has that domain.
pub async fn insert(
    tx: &mut Transaction<'_, Postgres>,
    publisher_id: &str,
    (url, domain): (&str, &str),
) -> AppResult<Option<SiteRow>> {
    let row = sqlx::query_as(
        r#"INSERT INTO publisher_site (id, "publisherId", domain, url) VALUES ($1, $2, $3, $4)
           ON CONFLICT ("publisherId", domain) DO NOTHING
           RETURNING id, domain, url, status, "createdAt""#,
    )
    .bind(helpers::cuid())
    .bind(publisher_id)
    .bind(domain)
    .bind(url)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(row)
}

pub async fn add(
    State(state): State<AppState>,
    ctx: PublisherCtx,
    Json(input): Json<AddSiteInput>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let (url, domain) = input.clean()?;
    let mut tx = state.db.begin().await?;
    let row = insert(&mut tx, &ctx.publisher.id, (&url, &domain))
        .await?
        .ok_or_else(|| AppError::Validation(format!("{domain} is already in your sites")))?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "site": site_json(row) }))))
}

/// Changes a site's address. A different domain is a different site, so it
/// goes back to review ("Getting ready").
pub async fn update(
    State(state): State<AppState>,
    ctx: PublisherCtx,
    Path(id): Path<String>,
    Json(input): Json<AddSiteInput>,
) -> AppResult<Json<Value>> {
    let (url, domain) = input.clean()?;
    let row: Option<SiteRow> = sqlx::query_as(
        r#"UPDATE publisher_site
              SET url = $3,
                  status = CASE WHEN domain = $4 THEN status ELSE 'GETTING_READY' END,
                  domain = $4
            WHERE id = $1 AND "publisherId" = $2
            RETURNING id, domain, url, status, "createdAt""#,
    )
    .bind(&id)
    .bind(&ctx.publisher.id)
    .bind(&url)
    .bind(&domain)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| match &e {
        sqlx::Error::Database(d) if d.is_unique_violation() => {
            AppError::Validation(format!("{domain} is already in your sites"))
        }
        _ => e.into(),
    })?;
    Ok(Json(json!({ "site": site_json(row.ok_or(AppError::NotFound)?) })))
}

pub async fn remove(
    State(state): State<AppState>,
    ctx: PublisherCtx,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let done = sqlx::query(r#"DELETE FROM publisher_site WHERE id = $1 AND "publisherId" = $2"#)
        .bind(&id)
        .bind(&ctx.publisher.id)
        .execute(&state.db)
        .await?;
    if done.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(Json(json!({ "ok": true })))
}
