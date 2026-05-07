use serde::Deserialize;

use crate::dto::ensure;
use crate::enums::DepositNetwork;
use crate::error::AppResult;
use crate::helpers::validation::is_tx_hash;

fn default_network() -> DepositNetwork {
    DepositNetwork::Sepolia
}

#[derive(Debug, Deserialize)]
pub struct DepositInput {
    #[serde(rename = "txHash")]
    pub tx_hash: String,
    #[serde(default = "default_network")]
    pub network: DepositNetwork,
}

impl DepositInput {
    pub fn validate(&self) -> AppResult<()> {
        ensure(is_tx_hash(&self.tx_hash), "Must be a 0x-prefixed 32-byte tx hash")?;
        Ok(())
    }
}
