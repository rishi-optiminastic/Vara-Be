use serde::Deserialize;

use crate::dto::ensure;
use crate::enums::Chain;
use crate::error::AppResult;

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
        ensure(self.to_address.trim().len() >= 20, "Enter a valid wallet address")?;
        ensure(self.to_address.trim().len() <= 80, "Address looks too long")?;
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
        ensure(self.payout_address.trim().len() >= 20, "Enter a valid wallet address")?;
        ensure(self.payout_address.trim().len() <= 80, "Address looks too long")?;
        Ok(())
    }
}
