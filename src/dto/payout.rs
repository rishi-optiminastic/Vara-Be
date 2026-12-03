use serde::Deserialize;

use crate::dto::ensure;
use crate::error::AppResult;

/// Smallest payout a publisher can request, in rupees.
pub const MIN_PAYOUT_INR: f64 = 500.0;

#[derive(Debug, Deserialize)]
pub struct WithdrawInput {
    #[serde(rename = "amountInr")]
    pub amount_inr: f64,
}

impl WithdrawInput {
    pub fn validate(&self) -> AppResult<()> {
        ensure(self.amount_inr.is_finite(), "Amount must be a number")?;
        ensure(self.amount_inr >= MIN_PAYOUT_INR, "Minimum payout is ₹500")?;
        Ok(())
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct ConfirmPayoutInput {
    /// Bank / UPI transfer reference. Optional: an admin may confirm first and
    /// back-fill the reference later.
    #[serde(default)]
    pub reference: Option<String>,
}

impl ConfirmPayoutInput {
    pub fn validate(&self) -> AppResult<()> {
        if let Some(r) = &self.reference {
            ensure(r.trim().len() <= 128, "reference must be at most 128 chars")?;
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
pub struct FinalizeStatementInput {
    #[serde(rename = "publisherId")]
    pub publisher_id: String,
}

impl FinalizeStatementInput {
    pub fn validate(&self) -> AppResult<()> {
        ensure(!self.publisher_id.trim().is_empty(), "publisherId required")?;
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
pub struct CreditEarningInput {
    #[serde(rename = "publisherId")]
    pub publisher_id: String,
    #[serde(default, rename = "placementId")]
    pub placement_id: Option<String>,
    #[serde(rename = "grossInr")]
    pub gross_inr: f64,
    #[serde(default)]
    pub impressions: i64,
    #[serde(default)]
    pub clicks: i64,
}

impl CreditEarningInput {
    pub fn validate(&self) -> AppResult<()> {
        ensure(
            self.gross_inr.is_finite() && self.gross_inr > 0.0,
            "Gross amount must be positive",
        )?;
        ensure(!self.publisher_id.trim().is_empty(), "publisherId required")?;
        Ok(())
    }
}
