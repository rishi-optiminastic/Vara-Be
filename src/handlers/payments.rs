//! Wallet top-ups through Razorpay.
//!
//! 1. `create_order`: the server fixes the amount and creates the Razorpay order.
//! 2. Checkout runs in the browser.
//! 3. `verify` (checkout success handler) and `razorpay_webhook` (server to
//!    server) both re-fetch the payment from Razorpay and credit the ledger
//!    exactly once per order. Nothing the browser sends is trusted for money.

use axum::{body::Bytes, extract::State, http::HeaderMap, Json};
use serde_json::{json, Value};

use crate::{
    auth::AdvertiserCtx,
    dto::payment::{TopupOrderInput, TopupVerifyInput, WebhookEvent},
    error::{AppError, AppResult},
    helpers::{self, wallet as wallet_helpers},
    ledger::{self, topup},
    razorpay::{self, Razorpay},
    state::AppState,
};

fn client(state: &AppState) -> AppResult<&Razorpay> {
    state.razorpay.as_deref().ok_or(AppError::ServiceUnavailable)
}

pub async fn create_order(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Json(input): Json<TopupOrderInput>,
) -> AppResult<Json<Value>> {
    let rzp = client(&state)?;
    let paise = input.paise()?;
    // The wallet is the signed-in user's, shared by all their accounts.
    wallet_helpers::get_or_create(&state, &ctx.session.user.id).await?;
    let id = helpers::cuid();
    let order = rzp.create_order(paise, &id, &ctx.session.user.id).await?;
    if order.amount != paise || order.currency != "INR" {
        return Err(AppError::Internal("razorpay returned a different amount".into()));
    }
    sqlx::query(
        r#"INSERT INTO payment_order (id, "userId", "advertiserId", "providerOrderId", "amountMicros")
           VALUES ($1, $2, $3, $4, $5)"#,
    )
    .bind(&id)
    .bind(&ctx.session.user.id)
    .bind(&ctx.advertiser.id)
    .bind(&order.id)
    .bind(paise * ledger::MICROS_PER_PAISE)
    .execute(&state.db)
    .await?;
    Ok(Json(json!({ "orderId": order.id, "amount": paise, "currency": "INR", "keyId": rzp.key_id() })))
}

pub async fn verify(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Json(input): Json<TopupVerifyInput>,
) -> AppResult<Json<Value>> {
    let rzp = client(&state)?;
    if !razorpay::valid_order_id(&input.order_id) || !razorpay::valid_payment_id(&input.payment_id) {
        return Err(AppError::Validation("Invalid payment reference".into()));
    }
    if !rzp.checkout_signature_ok(&input.order_id, &input.payment_id, &input.signature) {
        return Err(AppError::BadRequest("Payment signature is invalid".into()));
    }
    let owned: Option<(String,)> =
        sqlx::query_as(r#"SELECT id FROM payment_order WHERE "providerOrderId" = $1 AND "userId" = $2"#)
            .bind(&input.order_id)
            .bind(&ctx.session.user.id)
            .fetch_optional(&state.db)
            .await?;
    owned.ok_or(AppError::NotFound)?;
    let credited = settle(&state, rzp, &input.order_id, &input.payment_id).await?;
    let wallet = wallet_helpers::get_or_create(&state, &ctx.session.user.id).await?;
    Ok(Json(json!({ "credited": credited, "balanceMicros": wallet.balance_micros })))
}

/// Re-fetches the payment from Razorpay, captures it if only authorised, and
/// credits the ledger once it is captured. Returns whether this call credited.
pub(crate) async fn settle(state: &AppState, rzp: &Razorpay, order_id: &str, payment_id: &str) -> AppResult<bool> {
    let mut payment = rzp.fetch_payment(payment_id).await?;
    if payment.order_id.as_deref() != Some(order_id) || payment.currency != "INR" {
        return Err(AppError::Validation("Payment does not belong to this order".into()));
    }
    if payment.status == "authorized" {
        payment = rzp.capture(payment_id, payment.amount).await?;
    }
    if payment.status != "captured" {
        return Err(AppError::PaymentRequired(format!("Payment is {}", payment.status)));
    }
    let credit = topup::TopupCredit {
        provider_order_id: order_id,
        payment_id: &payment.id,
        amount_micros: payment.amount * ledger::MICROS_PER_PAISE,
    };
    topup::credit_topup(&state.db, credit).await
}

/// Razorpay webhook. Returns 2xx for every authentic event we have handled or
/// chosen to ignore, and 5xx only for our own failures so Razorpay retries.
pub async fn razorpay_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let rzp = client(&state)?;
    let signature = headers
        .get("x-razorpay-signature")
        .and_then(|v| v.to_str().ok())
        .ok_or(AppError::Unauthorized)?;
    match rzp.webhook_signature_ok(&body, signature) {
        None => return Err(AppError::ServiceUnavailable),
        Some(false) => return Err(AppError::Unauthorized),
        Some(true) => {}
    }
    let event: WebhookEvent =
        serde_json::from_slice(&body).map_err(|_| AppError::BadRequest("Invalid webhook body".into()))?;
    let Some(payment) = event.payload.payment.map(|p| p.entity) else {
        return Ok(Json(json!({ "ok": true, "ignored": event.event })));
    };
    let Some(order_id) = payment.order_id.clone().filter(|o| razorpay::valid_order_id(o)) else {
        return Ok(Json(json!({ "ok": true, "ignored": "no order" })));
    };
    let known: Option<(String,)> = sqlx::query_as(r#"SELECT id FROM payment_order WHERE "providerOrderId" = $1"#)
        .bind(&order_id)
        .fetch_optional(&state.db)
        .await?;
    if known.is_none() {
        return Ok(Json(json!({ "ok": true, "ignored": "unknown order" })));
    }
    handle_payment_event(&state, rzp, &event.event, &order_id, &payment).await
}

async fn handle_payment_event(
    state: &AppState,
    rzp: &Razorpay,
    event: &str,
    order_id: &str,
    payment: &razorpay::RzpPayment,
) -> AppResult<Json<Value>> {
    match event {
        "payment.captured" | "payment.authorized" | "order.paid" => {
            match settle(state, rzp, order_id, &payment.id).await {
                Ok(credited) => Ok(Json(json!({ "ok": true, "credited": credited }))),
                Err(e @ (AppError::Sqlx(_) | AppError::Internal(_))) => Err(e),
                Err(e) => {
                    tracing::warn!(order_id, payment_id = %payment.id, error = %e, "webhook payment not credited");
                    Ok(Json(json!({ "ok": false, "credited": false })))
                }
            }
        }
        "payment.failed" => {
            let reason = payment.error_description.as_deref().unwrap_or("Payment failed");
            topup::mark_order_failed(&state.db, order_id, reason).await?;
            Ok(Json(json!({ "ok": true, "credited": false })))
        }
        other => Ok(Json(json!({ "ok": true, "ignored": other }))),
    }
}
