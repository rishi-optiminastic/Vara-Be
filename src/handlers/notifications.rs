//! The header bell's notifications (audit #37), built from events the app
//! already records, so there is nothing extra to store or keep in sync.

use axum::{extract::State, Json};
use chrono::NaiveDateTime;
use serde_json::{json, Value};
use sqlx::Row;

use crate::{auth::AdvertiserCtx, error::AppResult, helpers::money::format_inr, state::AppState};

/// How far back the panel looks, and how many items it shows.
const DAYS: i32 = 30;
const LIMIT: usize = 20;

/// One wallet event, as read from `wallet_transaction`.
pub struct WalletEvent {
    pub id: String,
    pub kind: String,
    pub status: String,
    pub amount_micros: i64,
    pub at: NaiveDateTime,
}

/// The panel entry for a wallet event; `None` for events not worth a notification.
pub fn wallet_notification(e: &WalletEvent) -> Option<Value> {
    let amount = format_inr(e.amount_micros.abs());
    let (kind, title, body) = match (e.kind.as_str(), e.status.as_str()) {
        ("DEPOSIT", "COMPLETED") => {
            ("deposit", "Funds added", format!("{amount} was added to your ad wallet."))
        }
        ("DEPOSIT", "FAILED") => (
            "deposit_failed",
            "Payment failed",
            format!("Adding {amount} didn't go through. No money was taken."),
        ),
        ("REFUND", "COMPLETED") => {
            ("refund", "Refund received", format!("{amount} was returned to your ad wallet."))
        }
        _ => return None,
    };
    Some(json!({ "id": format!("tx-{}", e.id), "kind": kind, "title": title, "body": body,
                 "at": e.at.and_utc(), "href": "/dashboard/billing/transactions" }))
}

/// The panel entry for a campaign that reached its end date.
pub fn ended_notification(id: &str, name: &str, at: NaiveDateTime) -> Value {
    json!({ "id": format!("ended-{id}"), "kind": "campaign_ended", "title": "Campaign ended",
            "body": format!("{name} reached its end date and stopped serving."),
            "at": at.and_utc(), "href": format!("/dashboard/campaigns/{id}") })
}

/// Top-ups and refunds of the user's shared wallet.
async fn wallet_events(state: &AppState, user_id: &str) -> AppResult<Vec<Value>> {
    let rows = sqlx::query(
        r#"SELECT t.id, t.type::text AS kind, t.status::text AS status, t."amountMicros", t."occurredAt"
           FROM wallet_transaction t JOIN wallet w ON w.id = t."walletId"
           WHERE w."userId" = $1 AND t.type IN ('DEPOSIT', 'REFUND')
             AND t."occurredAt" > NOW() - make_interval(days => $2)
           ORDER BY t."occurredAt" DESC LIMIT 20"#,
    )
    .bind(user_id)
    .bind(DAYS)
    .fetch_all(&state.db)
    .await?;
    Ok(rows
        .iter()
        .filter_map(|r| {
            wallet_notification(&WalletEvent {
                id: r.get("id"),
                kind: r.get("kind"),
                status: r.get("status"),
                amount_micros: r.get("amountMicros"),
                at: r.get("occurredAt"),
            })
        })
        .collect())
}

async fn ended_campaigns(state: &AppState, advertiser: &str) -> AppResult<Vec<Value>> {
    let rows = sqlx::query(
        r#"SELECT id, name, "endDate" FROM campaign
           WHERE "advertiserId" = $1 AND status <> 'DRAFT' AND "endDate" IS NOT NULL
             AND "endDate" <= NOW() AND "endDate" > NOW() - make_interval(days => $2)
           ORDER BY "endDate" DESC LIMIT 20"#,
    )
    .bind(advertiser)
    .bind(DAYS)
    .fetch_all(&state.db)
    .await?;
    Ok(rows
        .iter()
        .map(|r| ended_notification(r.get("id"), r.get("name"), r.get("endDate")))
        .collect())
}

/// `GET /api/notifications`: the last 30 days, newest first, at most 20.
pub async fn list(State(state): State<AppState>, ctx: AdvertiserCtx) -> AppResult<Json<Value>> {
    let id = &ctx.advertiser.id;
    let (mut items, ended) =
        tokio::try_join!(wallet_events(&state, &ctx.session.user.id), ended_campaigns(&state, id))?;
    items.extend(ended);
    // ISO timestamps sort correctly as strings.
    items.sort_by(|a, b| b["at"].as_str().cmp(&a["at"].as_str()));
    items.truncate(LIMIT);
    Ok(Json(json!({ "notifications": items })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(kind: &str, status: &str) -> WalletEvent {
        let at = NaiveDateTime::parse_from_str("2026-12-10 09:30:00", "%Y-%m-%d %H:%M:%S").unwrap();
        WalletEvent {
            id: "t1".into(),
            kind: kind.into(),
            status: status.into(),
            amount_micros: 25_000_000_000,
            at,
        }
    }

    #[test]
    fn completed_deposit_and_refund_are_announced() {
        let d = wallet_notification(&ev("DEPOSIT", "COMPLETED")).unwrap();
        assert_eq!(d["title"], "Funds added");
        assert_eq!(d["body"], "₹25,000.00 was added to your ad wallet.");
        assert_eq!(wallet_notification(&ev("REFUND", "COMPLETED")).unwrap()["kind"], "refund");
    }

    #[test]
    fn failed_deposit_says_no_money_taken() {
        let f = wallet_notification(&ev("DEPOSIT", "FAILED")).unwrap();
        assert!(f["body"].as_str().unwrap().contains("No money was taken"));
    }

    #[test]
    fn times_are_sent_as_utc() {
        assert_eq!(
            wallet_notification(&ev("DEPOSIT", "COMPLETED")).unwrap()["at"],
            "2026-12-10T09:30:00Z"
        );
    }

    #[test]
    fn pending_deposits_and_ad_spend_are_not_notifications() {
        assert!(wallet_notification(&ev("DEPOSIT", "PENDING")).is_none());
        assert!(wallet_notification(&ev("AD_SPEND", "COMPLETED")).is_none());
    }
}
