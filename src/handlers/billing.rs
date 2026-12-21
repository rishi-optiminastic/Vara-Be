//! Billing details and receipts (audit #40). A receipt is issued for every
//! completed wallet top-up and a refund note for every completed refund. Each
//! gets the next number in one series and keeps a copy of who it was made out to.

use axum::{extract::State, Json};
use serde_json::{json, Value};

use crate::{
    auth::AdvertiserCtx, dto::billing::BillingProfileInput, error::AppResult, helpers, ledger::Tx,
    state::AppState,
};

const PROFILE_JSON: &str = r#"json_build_object(
    'legalName', bp."legalName", 'gstin', bp.gstin, 'addressLine1', bp."addressLine1",
    'addressLine2', bp."addressLine2", 'city', bp.city, 'state', bp.state,
    'postalCode', bp."postalCode", 'country', bp.country)"#;

/// `GET /api/billing/profile`: the saved billing details, or `null`.
pub async fn get_profile(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
) -> AppResult<Json<Value>> {
    let sql =
        format!(r#"SELECT {PROFILE_JSON} FROM billing_profile bp WHERE bp."userId" = $1"#);
    // Billing details belong to the user (one wallet, one set of details).
    let profile: Option<Value> =
        sqlx::query_scalar(&sql).bind(&ctx.session.user.id).fetch_optional(&state.db).await?;
    Ok(Json(json!({ "profile": profile })))
}

/// `PUT /api/billing/profile`: save the billing details. Receipts already
/// issued keep the details they were issued with.
pub async fn put_profile(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Json(input): Json<BillingProfileInput>,
) -> AppResult<Json<Value>> {
    let p = input.validated()?;
    let sql = format!(
        r#"INSERT INTO billing_profile AS bp ("userId", "legalName", gstin, "addressLine1", "addressLine2",
                                              city, state, "postalCode", "updatedAt")
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, NOW())
           ON CONFLICT ("userId") DO UPDATE SET
             "legalName" = EXCLUDED."legalName", gstin = EXCLUDED.gstin,
             "addressLine1" = EXCLUDED."addressLine1", "addressLine2" = EXCLUDED."addressLine2",
             city = EXCLUDED.city, state = EXCLUDED.state, "postalCode" = EXCLUDED."postalCode",
             "updatedAt" = NOW()
           RETURNING {PROFILE_JSON}"#
    );
    let saved: Value = sqlx::query_scalar(&sql)
        .bind(&ctx.session.user.id)
        .bind(&p.legal_name)
        .bind(&p.gstin)
        .bind(&p.address_line1)
        .bind(&p.address_line2)
        .bind(&p.city)
        .bind(&p.state)
        .bind(&p.postal_code)
        .fetch_one(&state.db)
        .await?;
    Ok(Json(json!({ "profile": saved })))
}

type Pending = (String, String, i64, chrono::NaiveDateTime, Option<String>);

/// Who the user's documents are made out to right now. `projectName` keeps
/// the stored format of older documents; it now holds the person's name.
async fn billed_to(tx: &mut Tx<'_>, user_id: &str) -> AppResult<Value> {
    let sql = format!(
        r#"SELECT json_build_object('projectName', u.name, 'email', u.email,
                  'profile', CASE WHEN bp."userId" IS NULL THEN NULL ELSE {PROFILE_JSON} END)
           FROM "user" u LEFT JOIN billing_profile bp ON bp."userId" = u.id
           WHERE u.id = $1"#
    );
    Ok(sqlx::query_scalar(&sql).bind(user_id).fetch_one(&mut **tx).await?)
}

/// Issues documents for completed top-ups and refunds that don't have one yet,
/// oldest first. A per-user lock stops two requests issuing the same one.
async fn issue_missing(tx: &mut Tx<'_>, user_id: &str) -> AppResult<()> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('billing:' || $1))")
        .bind(user_id)
        .execute(&mut **tx)
        .await?;
    let pending: Vec<Pending> = sqlx::query_as(
        r#"SELECT t.id, t.type::text, t."amountMicros", t."occurredAt", t.reference
           FROM wallet_transaction t
           JOIN wallet w ON w.id = t."walletId"
           LEFT JOIN billing_document d ON d."walletTransactionId" = t.id
           WHERE w."userId" = $1 AND t.status = 'COMPLETED'
             AND t.type IN ('DEPOSIT', 'REFUND') AND d.id IS NULL
           ORDER BY t."occurredAt", t.id"#,
    )
    .bind(user_id)
    .fetch_all(&mut **tx)
    .await?;
    if pending.is_empty() {
        return Ok(());
    }
    let to = billed_to(tx, user_id).await?;
    for (tx_id, kind, amount, paid_at, reference) in pending {
        let (kind, prefix) =
            if kind == "REFUND" { ("REFUND", "VA-RF-") } else { ("RECEIPT", "VA-R-") };
        sqlx::query(
            r#"INSERT INTO billing_document (id, "userId", kind, number, "walletTransactionId",
                                             "amountMicros", "paidAt", reference, "billedTo")
               VALUES ($1, $2, $3, $4 || lpad(nextval('billing_document_number_seq')::text, 6, '0'),
                       $5, $6, $7, $8, $9)"#,
        )
        .bind(helpers::cuid())
        .bind(user_id)
        .bind(kind)
        .bind(prefix)
        .bind(&tx_id)
        .bind(amount.abs())
        .bind(paid_at)
        .bind(&reference)
        .bind(&to)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

/// `GET /api/billing/documents`: receipts and refund notes, newest first.
pub async fn list_documents(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
) -> AppResult<Json<Value>> {
    let mut tx = state.db.begin().await?;
    issue_missing(&mut tx, &ctx.session.user.id).await?;
    tx.commit().await?;
    let rows: Vec<Value> = sqlx::query_scalar(
        r#"SELECT json_build_object('id', id, 'kind', kind, 'number', number,
                  'amountMicros', "amountMicros"::text, 'paidAt', "paidAt", 'reference', reference)
           FROM billing_document WHERE "userId" = $1
           ORDER BY "paidAt" DESC, number DESC"#,
    )
    .bind(&ctx.session.user.id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(json!({ "documents": rows })))
}
