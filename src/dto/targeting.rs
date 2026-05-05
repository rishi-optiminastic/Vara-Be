use serde::Deserialize;

use crate::enums::*;

#[derive(Debug, Deserialize)]
pub struct TargetingInput {
    #[serde(default)]
    pub chains: Vec<Chain>,
    #[serde(default)]
    pub geos: Vec<String>,
    #[serde(default, rename = "deviceTypes")]
    pub device_types: Vec<DeviceType>,
    #[serde(default, rename = "segmentIds")]
    pub segment_ids: Vec<String>,
    #[serde(default, rename = "minWalletAgeDays")]
    pub min_wallet_age_days: Option<i32>,
    #[serde(default, rename = "minPortfolioUsd")]
    pub min_portfolio_usd: Option<f64>,
    #[serde(default, rename = "holdsAnyContract")]
    pub holds_any_contract: Vec<String>,
    #[serde(default, rename = "excludesContracts")]
    pub excludes_contracts: Vec<String>,
}
