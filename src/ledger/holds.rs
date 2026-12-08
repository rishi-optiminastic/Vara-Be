//! Campaign holds. An active campaign's unspent budget is locked in the
//! advertiser's wallet as ONE pending transfer (wallet -> campaign_holds).
//! Changing the amount voids the current hold and creates a new one, which
//! is exactly how TigerBeetle pending transfers behave.
//!
//! Lock order everywhere: wallet row, then campaign row.

use super::{pend, pending_amount, void, Transfer, Tx, CAMPAIGN_HOLDS};
use crate::{error::AppResult, helpers};

pub struct CampaignHold {
    pub campaign_id: String,
    pub wallet_id: String,
    pub account: String,
}

/// Current hold amount for a campaign (0 if none). Caller holds the locks.
pub async fn current(tx: &mut Tx<'_>, campaign_id: &str) -> AppResult<(Option<String>, i64)> {
    let hold_id: Option<String> =
        sqlx::query_scalar(r#"SELECT "holdTransferId" FROM campaign WHERE id = $1 FOR UPDATE"#)
            .bind(campaign_id)
            .fetch_one(&mut **tx)
            .await?;
    let amount = match &hold_id {
        Some(id) => pending_amount(tx, id).await?,
        None => 0,
    };
    Ok((hold_id, amount))
}

/// Moves the campaign's hold to exactly `target` micros and mirrors it onto
/// `campaign.reservedMicros` and `wallet.reservedMicros`. Returns 402 if the
/// wallet cannot cover the increase. Caller holds the wallet lock.
pub async fn set(tx: &mut Tx<'_>, h: &CampaignHold, target: i64) -> AppResult<()> {
    let (hold_id, held) = current(tx, &h.campaign_id).await?;
    if held == target.max(0) {
        return Ok(());
    }
    if let Some(id) = &hold_id {
        void(tx, id).await?;
    }
    let new_id = if target > 0 {
        let id = format!("hold:{}:{}", h.campaign_id, helpers::cuid());
        let t = Transfer { id: &id, debit: &h.account, credit: CAMPAIGN_HOLDS, amount: target, code: "campaign_hold", reference: Some(&h.campaign_id) };
        pend(tx, t).await?;
        Some(id)
    } else {
        None
    };
    let target = target.max(0);
    sqlx::query(r#"UPDATE campaign SET "holdTransferId" = $2, "reservedMicros" = $3 WHERE id = $1"#)
        .bind(&h.campaign_id)
        .bind(&new_id)
        .bind(target)
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        r#"UPDATE wallet SET "reservedMicros" = GREATEST(0, "reservedMicros" + $2), "updatedAt" = NOW() WHERE id = $1"#,
    )
    .bind(&h.wallet_id)
    .bind(target - held)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Free money in the wallet account: posted credits - posted debits - pending debits.
pub async fn available(tx: &mut Tx<'_>, account: &str) -> AppResult<i64> {
    let v: i64 = sqlx::query_scalar(
        r#"SELECT "creditsPostedMicros" - "debitsPostedMicros" - "debitsPendingMicros" FROM ledger_account WHERE id = $1"#,
    )
    .bind(account)
    .fetch_one(&mut **tx)
    .await?;
    Ok(v)
}
