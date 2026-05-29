use serde::Deserialize;

use crate::dto::ensure;
use crate::enums::Chain;
use crate::error::AppResult;
use crate::helpers::validation::is_evm_or_solana;

#[derive(Debug, Deserialize)]
pub struct WithdrawInput {
    #[serde(rename = "amountUsdcCents")]
    pub amount_usdc_cents: i32,
    pub chain: Chain,
    #[serde(rename = "toAddress")]
    pub to_address: String,
}

impl WithdrawInput {
    pub fn validate(&self) -> AppResult<()> {
        ensure(self.amount_usdc_cents > 0, "Amount must be positive")?;
        ensure(is_evm_or_solana(self.to_address.trim()), "Enter a valid wallet address")?;
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
pub struct PayoutAddressInput {
    #[serde(rename = "payoutAddress")]
    pub payout_address: String,
    #[serde(rename = "payoutChain")]
    pub payout_chain: Chain,
}

impl PayoutAddressInput {
    pub fn validate(&self) -> AppResult<()> {
        ensure(is_evm_or_solana(self.payout_address.trim()), "Enter a valid wallet address")?;
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
pub struct ConfirmPayoutInput {
    #[serde(rename = "txHash")]
    pub tx_hash: String,
}

impl ConfirmPayoutInput {
    pub fn validate(&self) -> AppResult<()> {
        let h = self.tx_hash.trim();
        ensure(h.starts_with("0x") && h.len() == 66, "txHash must be 0x + 64 hex chars")?;
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
pub struct CreditEarningInput {
    #[serde(rename = "publisherId")]
    pub publisher_id: String,
    #[serde(default, rename = "placementId")]
    pub placement_id: Option<String>,
    #[serde(rename = "grossUsdcCents")]
    pub gross_usdc_cents: i32,
    #[serde(default)]
    pub impressions: i64,
    #[serde(default)]
    pub clicks: i64,
}

impl CreditEarningInput {
    pub fn validate(&self) -> AppResult<()> {
        ensure(self.gross_usdc_cents > 0, "Gross amount must be positive")?;
        ensure(!self.publisher_id.trim().is_empty(), "publisherId required")?;
        Ok(())
    }
}
