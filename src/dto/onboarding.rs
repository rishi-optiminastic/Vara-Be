use serde::Deserialize;

use crate::dto::ensure;
use crate::enums::*;
use crate::error::AppResult;
use crate::helpers::validation::{is_email, is_evm_or_solana, is_url};

// DSP advertiser onboarding. The Prisma schema currently only exposes a subset
// of fields on `advertiser`; we accept the full payload but only persist the
// columns that exist (projectName, websiteUrl, chain, contractAddrs).
#[derive(Debug, Deserialize)]
pub struct AdvertiserOnboardingInput {
    #[serde(rename = "projectName")]
    pub project_name: String,
    #[serde(default, rename = "websiteUrl")]
    pub website_url: Option<String>,
    #[serde(default, rename = "contactEmail")]
    pub contact_email: Option<String>,
    #[serde(default, rename = "primaryWalletAddress")]
    pub primary_wallet_address: Option<String>,
    #[serde(default, rename = "supportedChains")]
    pub supported_chains: Vec<Chain>,
    #[serde(default, rename = "tokenContracts")]
    pub token_contracts: Vec<String>,
    #[serde(default, rename = "nftContracts")]
    pub nft_contracts: Vec<String>,
    #[serde(default, rename = "treasuryWallets")]
    pub treasury_wallets: Vec<String>,
    #[serde(default, rename = "campaignWallets")]
    pub campaign_wallets: Vec<String>,
}

impl AdvertiserOnboardingInput {
    pub fn validate(&self) -> AppResult<()> {
        ensure(self.project_name.trim().len() >= 2, "Project name too short")?;
        if let Some(url) = &self.website_url {
            if !url.is_empty() {
                ensure(is_url(url), "Enter a valid URL")?;
            }
        }
        if let Some(e) = &self.contact_email {
            if !e.is_empty() {
                ensure(is_email(e), "Enter a valid email")?;
            }
        }
        if let Some(addr) = &self.primary_wallet_address {
            ensure(is_evm_or_solana(addr), "Enter a valid wallet address")?;
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
pub struct SspOnboardingInput {
    #[serde(rename = "siteName")]
    pub site_name: String,
    #[serde(rename = "primaryUrl")]
    pub primary_url: String,
    #[serde(default, rename = "contactEmail")]
    pub contact_email: Option<String>,
    #[serde(rename = "inventoryCategory")]
    pub inventory_category: InventoryCategory,
    #[serde(rename = "payoutWalletAddress")]
    pub payout_wallet_address: String,
    #[serde(rename = "payoutChain")]
    pub payout_chain: Chain,
    #[serde(default, rename = "audienceChains")]
    pub audience_chains: Vec<Chain>,
    #[serde(default, rename = "adFormats")]
    pub ad_formats: Vec<AdFormat>,
}

impl SspOnboardingInput {
    pub fn validate(&self) -> AppResult<()> {
        ensure(self.site_name.trim().len() >= 2, "Site name too short")?;
        ensure(is_url(&self.primary_url), "Enter a valid URL")?;
        ensure(is_evm_or_solana(&self.payout_wallet_address), "Enter a valid wallet address")?;
        ensure(!self.audience_chains.is_empty(), "Pick at least one chain")?;
        ensure(!self.ad_formats.is_empty(), "Pick at least one ad format")?;
        Ok(())
    }
}
