//! GET/PUT the publisher's payee name and address.

use axum::{extract::State, Json};
use serde_json::{json, Value};

use crate::{auth::PublisherCtx, dto::payment_profile::PaymentProfileInput, error::AppResult, state::AppState};

type Row = (String, String, String, Option<String>, String, String, String, Option<String>);

fn to_json(r: Row) -> Value {
    json!({
        "accountType": r.0, "name": r.1, "addressLine1": r.2, "addressLine2": r.3,
        "city": r.4, "postalCode": r.5, "state": r.6, "phone": r.7,
    })
}

pub async fn get(State(state): State<AppState>, ctx: PublisherCtx) -> AppResult<Json<Value>> {
    let row: Option<Row> = sqlx::query_as(
        r#"SELECT "accountType", name, "addressLine1", "addressLine2", city, "postalCode", state, phone
           FROM publisher_payment_profile WHERE "publisherId" = $1"#,
    )
    .bind(&ctx.publisher.id)
    .fetch_optional(&state.db)
    .await?;
    Ok(Json(json!({ "profile": row.map(to_json) })))
}

pub async fn put(
    State(state): State<AppState>,
    ctx: PublisherCtx,
    Json(input): Json<PaymentProfileInput>,
) -> AppResult<Json<Value>> {
    let p = input.clean()?;
    let row: Row = sqlx::query_as(
        r#"INSERT INTO publisher_payment_profile
             ("publisherId", "accountType", name, "addressLine1", "addressLine2", city, "postalCode", state, phone)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
           ON CONFLICT ("publisherId") DO UPDATE SET
             "accountType" = EXCLUDED."accountType", name = EXCLUDED.name,
             "addressLine1" = EXCLUDED."addressLine1", "addressLine2" = EXCLUDED."addressLine2",
             city = EXCLUDED.city, "postalCode" = EXCLUDED."postalCode", state = EXCLUDED.state,
             phone = EXCLUDED.phone, "updatedAt" = NOW()
           RETURNING "accountType", name, "addressLine1", "addressLine2", city, "postalCode", state, phone"#,
    )
    .bind(&ctx.publisher.id)
    .bind(&p.account_type)
    .bind(&p.name)
    .bind(&p.address_line1)
    .bind(&p.address_line2)
    .bind(&p.city)
    .bind(&p.postal_code)
    .bind(&p.state)
    .bind(&p.phone)
    .fetch_one(&state.db)
    .await?;
    Ok(Json(json!({ "profile": to_json(row) })))
}
