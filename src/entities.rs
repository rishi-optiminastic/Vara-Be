use chrono::{NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

use crate::enums::*;

// ========== Auth (Better Auth) ==========

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct User {
    pub id: String,
    pub name: String,
    pub email: String,
    #[sqlx(rename = "emailVerified")]
    #[serde(rename = "emailVerified")]
    pub email_verified: bool,
    pub image: Option<String>,
    #[sqlx(rename = "activeAdvertiserId")]
    #[serde(rename = "activeAdvertiserId")]
    pub active_advertiser_id: Option<String>,
    #[sqlx(rename = "createdAt")]
    #[serde(rename = "createdAt")]
    pub created_at: NaiveDateTime,
    #[sqlx(rename = "updatedAt")]
    #[serde(rename = "updatedAt")]
    pub updated_at: NaiveDateTime,
}

// ========== DSP ==========

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct Advertiser {
    pub id: String,
    #[sqlx(rename = "userId")]
    #[serde(rename = "userId")]
    pub user_id: String,
    #[sqlx(rename = "projectName")]
    #[serde(rename = "projectName")]
    pub project_name: String,
    #[sqlx(rename = "websiteUrl")]
    #[serde(rename = "websiteUrl")]
    pub website_url: Option<String>,
    #[sqlx(rename = "contractAddrs")]
    #[serde(rename = "contractAddrs")]
    pub contract_addrs: Vec<String>,
    pub chain: Chain,
    #[sqlx(rename = "createdAt")]
    #[serde(rename = "createdAt")]
    pub created_at: NaiveDateTime,
    #[sqlx(rename = "updatedAt")]
    #[serde(rename = "updatedAt")]
    pub updated_at: NaiveDateTime,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct Campaign {
    pub id: String,
    #[sqlx(rename = "advertiserId")]
    #[serde(rename = "advertiserId")]
    pub advertiser_id: String,
    pub name: String,
    pub description: Option<String>,
    pub vertical: Vertical,
    pub status: CampaignStatus,
    pub objective: Objective,
    #[sqlx(rename = "pricingModel")]
    #[serde(rename = "pricingModel")]
    pub pricing_model: PricingModel,
    #[sqlx(rename = "bidStrategy")]
    #[serde(rename = "bidStrategy")]
    pub bid_strategy: BidStrategy,
    pub pacing: Pacing,
    #[sqlx(rename = "budgetUsdCents")]
    #[serde(rename = "budgetUsdCents")]
    pub budget_usd_cents: i32,
    #[sqlx(rename = "reservedUsdcCents")]
    #[serde(rename = "reservedUsdcCents")]
    pub reserved_usdc_cents: i32,
    #[sqlx(rename = "spentUsdcCents")]
    #[serde(rename = "spentUsdcCents")]
    pub spent_usdc_cents: i32,
    #[sqlx(rename = "dailyCapUsdCents")]
    #[serde(rename = "dailyCapUsdCents")]
    pub daily_cap_usd_cents: Option<i32>,
    #[sqlx(rename = "bidUsdCents")]
    #[serde(rename = "bidUsdCents")]
    pub bid_usd_cents: i32,
    #[sqlx(rename = "frequencyCapPerWallet")]
    #[serde(rename = "frequencyCapPerWallet")]
    pub frequency_cap_per_wallet: Option<i32>,
    #[sqlx(rename = "frequencyCapHours")]
    #[serde(rename = "frequencyCapHours")]
    pub frequency_cap_hours: Option<i32>,
    #[sqlx(rename = "startDate")]
    #[serde(rename = "startDate")]
    pub start_date: NaiveDateTime,
    #[sqlx(rename = "endDate")]
    #[serde(rename = "endDate")]
    pub end_date: Option<NaiveDateTime>,
    #[sqlx(rename = "conversionContract")]
    #[serde(rename = "conversionContract")]
    pub conversion_contract: Option<String>,
    #[sqlx(rename = "conversionEvent")]
    #[serde(rename = "conversionEvent")]
    pub conversion_event: Option<String>,
    #[sqlx(rename = "conversionWindowDays")]
    #[serde(rename = "conversionWindowDays")]
    pub conversion_window_days: Option<i32>,
    #[sqlx(rename = "brandSafetyKeywords")]
    #[serde(rename = "brandSafetyKeywords")]
    pub brand_safety_keywords: Vec<String>,
    #[sqlx(rename = "createdAt")]
    #[serde(rename = "createdAt")]
    pub created_at: NaiveDateTime,
    #[sqlx(rename = "updatedAt")]
    #[serde(rename = "updatedAt")]
    pub updated_at: NaiveDateTime,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct AdGroup {
    pub id: String,
    #[sqlx(rename = "campaignId")]
    #[serde(rename = "campaignId")]
    pub campaign_id: String,
    pub name: String,
    pub status: CampaignStatus,
    #[sqlx(rename = "bidUsdCents")]
    #[serde(rename = "bidUsdCents")]
    pub bid_usd_cents: i32,
    #[sqlx(rename = "pricingModel")]
    #[serde(rename = "pricingModel")]
    pub pricing_model: PricingModel,
    #[sqlx(rename = "bidStrategy")]
    #[serde(rename = "bidStrategy")]
    pub bid_strategy: BidStrategy,
    #[sqlx(rename = "dailyCapUsdCents")]
    #[serde(rename = "dailyCapUsdCents")]
    pub daily_cap_usd_cents: Option<i32>,
    #[sqlx(rename = "startDate")]
    #[serde(rename = "startDate")]
    pub start_date: Option<NaiveDateTime>,
    #[sqlx(rename = "endDate")]
    #[serde(rename = "endDate")]
    pub end_date: Option<NaiveDateTime>,
    #[sqlx(rename = "createdAt")]
    #[serde(rename = "createdAt")]
    pub created_at: NaiveDateTime,
    #[sqlx(rename = "updatedAt")]
    #[serde(rename = "updatedAt")]
    pub updated_at: NaiveDateTime,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct AdGroupTargeting {
    pub id: String,
    #[sqlx(rename = "adGroupId")]
    #[serde(rename = "adGroupId")]
    pub ad_group_id: String,
    pub chains: Vec<Chain>,
    pub geos: Vec<String>,
    #[sqlx(rename = "deviceTypes")]
    #[serde(rename = "deviceTypes")]
    pub device_types: Vec<DeviceType>,
    #[sqlx(rename = "segmentIds")]
    #[serde(rename = "segmentIds")]
    pub segment_ids: Vec<String>,
    #[sqlx(rename = "holdsAnyContract")]
    #[serde(rename = "holdsAnyContract")]
    pub holds_any_contract: Vec<String>,
    #[sqlx(rename = "excludesContracts")]
    #[serde(rename = "excludesContracts")]
    pub excludes_contracts: Vec<String>,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct Targeting {
    pub id: String,
    #[sqlx(rename = "campaignId")]
    #[serde(rename = "campaignId")]
    pub campaign_id: String,
    pub chains: Vec<Chain>,
    pub geos: Vec<String>,
    #[sqlx(rename = "deviceTypes")]
    #[serde(rename = "deviceTypes")]
    pub device_types: Vec<DeviceType>,
    #[sqlx(rename = "segmentIds")]
    #[serde(rename = "segmentIds")]
    pub segment_ids: Vec<String>,
    #[sqlx(rename = "minWalletAgeDays")]
    #[serde(rename = "minWalletAgeDays")]
    pub min_wallet_age_days: Option<i32>,
    #[sqlx(rename = "minPortfolioUsdCents")]
    #[serde(rename = "minPortfolioUsdCents")]
    pub min_portfolio_usd_cents: Option<i32>,
    #[sqlx(rename = "holdsAnyContract")]
    #[serde(rename = "holdsAnyContract")]
    pub holds_any_contract: Vec<String>,
    #[sqlx(rename = "excludesContracts")]
    #[serde(rename = "excludesContracts")]
    pub excludes_contracts: Vec<String>,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct Creative {
    pub id: String,
    #[sqlx(rename = "campaignId")]
    #[serde(rename = "campaignId")]
    pub campaign_id: String,
    pub name: String,
    pub format: CreativeFormat,
    pub width: i32,
    pub height: i32,
    #[sqlx(rename = "assetUrl")]
    #[serde(rename = "assetUrl")]
    pub asset_url: String,
    #[sqlx(rename = "clickUrl")]
    #[serde(rename = "clickUrl")]
    pub click_url: String,
    #[sqlx(rename = "walletConnectCta")]
    #[serde(rename = "walletConnectCta")]
    pub wallet_connect_cta: bool,
    #[sqlx(rename = "createdAt")]
    #[serde(rename = "createdAt")]
    pub created_at: NaiveDateTime,
}

// ========== Multi-format ads ==========

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct Asset {
    pub id: String,
    #[sqlx(rename = "advertiserId")]
    #[serde(rename = "advertiserId")]
    pub advertiser_id: String,
    #[sqlx(rename = "type")]
    #[serde(rename = "type")]
    pub r#type: AssetType,
    pub status: AssetStatus,
    #[sqlx(rename = "textValue")]
    #[serde(rename = "textValue")]
    pub text_value: Option<String>,
    #[sqlx(rename = "fileUrl")]
    #[serde(rename = "fileUrl")]
    pub file_url: Option<String>,
    #[sqlx(rename = "fileMimeType")]
    #[serde(rename = "fileMimeType")]
    pub file_mime_type: Option<String>,
    #[sqlx(rename = "fileBytes")]
    #[serde(rename = "fileBytes")]
    pub file_bytes: Option<i32>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    #[sqlx(rename = "durationMs")]
    #[serde(rename = "durationMs")]
    pub duration_ms: Option<i32>,
    #[sqlx(rename = "aspectRatio")]
    #[serde(rename = "aspectRatio")]
    pub aspect_ratio: Option<String>,
    #[sqlx(rename = "gatedByContract")]
    #[serde(rename = "gatedByContract")]
    pub gated_by_contract: Option<String>,
    #[sqlx(rename = "createdAt")]
    #[serde(rename = "createdAt")]
    pub created_at: NaiveDateTime,
    #[sqlx(rename = "updatedAt")]
    #[serde(rename = "updatedAt")]
    pub updated_at: NaiveDateTime,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct Ad {
    pub id: String,
    #[sqlx(rename = "adGroupId")]
    #[serde(rename = "adGroupId")]
    pub ad_group_id: String,
    pub name: String,
    #[sqlx(rename = "type")]
    #[serde(rename = "type")]
    pub r#type: AdType,
    pub status: AdStatus,
    #[sqlx(rename = "trafficShare")]
    #[serde(rename = "trafficShare")]
    pub traffic_share: i32,
    #[sqlx(rename = "clickUrl")]
    #[serde(rename = "clickUrl")]
    pub click_url: String,
    #[sqlx(rename = "finalUrlSuffix")]
    #[serde(rename = "finalUrlSuffix")]
    pub final_url_suffix: Option<String>,
    #[sqlx(rename = "hasMinAssets")]
    #[serde(rename = "hasMinAssets")]
    pub has_min_assets: bool,
    #[sqlx(rename = "createdAt")]
    #[serde(rename = "createdAt")]
    pub created_at: NaiveDateTime,
    #[sqlx(rename = "updatedAt")]
    #[serde(rename = "updatedAt")]
    pub updated_at: NaiveDateTime,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct AdAssetLink {
    pub id: String,
    #[sqlx(rename = "adId")]
    #[serde(rename = "adId")]
    pub ad_id: String,
    #[sqlx(rename = "assetId")]
    #[serde(rename = "assetId")]
    pub asset_id: String,
    pub role: AssetRole,
    pub weight: i32,
}

/// Ad detail bundle returned by the ads handler. The DTO shape mirrors what
/// the wizard and ad-detail page need in a single roundtrip — the Ad itself
/// plus its assets joined through `AdAssetLink`.
#[derive(Debug, Clone, Serialize)]
pub struct AdWithAssets {
    #[serde(flatten)]
    pub ad: Ad,
    pub assets: Vec<AdAssetRef>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AdAssetRef {
    pub role: AssetRole,
    pub weight: i32,
    pub asset: Asset,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct WalletSegment {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub description: String,
    pub chain: Option<Chain>,
    #[sqlx(rename = "estSize")]
    #[serde(rename = "estSize")]
    pub est_size: i32,
    #[sqlx(rename = "createdAt")]
    #[serde(rename = "createdAt")]
    pub created_at: NaiveDateTime,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct MetricDaily {
    pub id: String,
    #[sqlx(rename = "campaignId")]
    #[serde(rename = "campaignId")]
    pub campaign_id: String,
    pub date: NaiveDate,
    pub impressions: i32,
    pub clicks: i32,
    #[sqlx(rename = "walletConnects")]
    #[serde(rename = "walletConnects")]
    pub wallet_connects: i32,
    #[sqlx(rename = "onChainConvs")]
    #[serde(rename = "onChainConvs")]
    pub on_chain_convs: i32,
    #[sqlx(rename = "spendUsdCents")]
    #[serde(rename = "spendUsdCents")]
    pub spend_usd_cents: i32,
}

// ========== Wallet (advertiser) ==========

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct Wallet {
    pub id: String,
    #[sqlx(rename = "advertiserId")]
    #[serde(rename = "advertiserId")]
    pub advertiser_id: String,
    #[sqlx(rename = "balanceUsdcCents")]
    #[serde(rename = "balanceUsdcCents")]
    pub balance_usdc_cents: i32,
    #[sqlx(rename = "pendingUsdcCents")]
    #[serde(rename = "pendingUsdcCents")]
    pub pending_usdc_cents: i32,
    #[sqlx(rename = "reservedUsdcCents")]
    #[serde(rename = "reservedUsdcCents")]
    pub reserved_usdc_cents: i32,
    #[sqlx(rename = "totalDepositedUsdcCents")]
    #[serde(rename = "totalDepositedUsdcCents")]
    pub total_deposited_usdc_cents: i32,
    #[sqlx(rename = "totalSpentUsdcCents")]
    #[serde(rename = "totalSpentUsdcCents")]
    pub total_spent_usdc_cents: i32,
    #[sqlx(rename = "createdAt")]
    #[serde(rename = "createdAt")]
    pub created_at: NaiveDateTime,
    #[sqlx(rename = "updatedAt")]
    #[serde(rename = "updatedAt")]
    pub updated_at: NaiveDateTime,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct Deposit {
    pub id: String,
    #[sqlx(rename = "walletId")]
    #[serde(rename = "walletId")]
    pub wallet_id: String,
    pub chain: Chain,
    pub network: DepositNetwork,
    #[sqlx(rename = "txHash")]
    #[serde(rename = "txHash")]
    pub tx_hash: String,
    #[sqlx(rename = "fromAddress")]
    #[serde(rename = "fromAddress")]
    pub from_address: String,
    #[sqlx(rename = "toAddress")]
    #[serde(rename = "toAddress")]
    pub to_address: String,
    #[sqlx(rename = "amountUsdcCents")]
    #[serde(rename = "amountUsdcCents")]
    pub amount_usdc_cents: i32,
    pub status: DepositStatus,
    #[sqlx(rename = "blockNumber")]
    #[serde(rename = "blockNumber")]
    pub block_number: Option<i32>,
    #[sqlx(rename = "confirmedAt")]
    #[serde(rename = "confirmedAt")]
    pub confirmed_at: Option<NaiveDateTime>,
    #[sqlx(rename = "createdAt")]
    #[serde(rename = "createdAt")]
    pub created_at: NaiveDateTime,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct WalletTransaction {
    pub id: String,
    #[sqlx(rename = "walletId")]
    #[serde(rename = "walletId")]
    pub wallet_id: String,
    #[sqlx(rename = "type")]
    #[serde(rename = "type")]
    pub r#type: WalletTxType,
    pub status: WalletTxStatus,
    #[sqlx(rename = "amountUsdcCents")]
    #[serde(rename = "amountUsdcCents")]
    pub amount_usdc_cents: i32,
    pub description: String,
    pub source: String,
    #[sqlx(rename = "txHash")]
    #[serde(rename = "txHash")]
    pub tx_hash: Option<String>,
    #[sqlx(rename = "depositId")]
    #[serde(rename = "depositId")]
    pub deposit_id: Option<String>,
    #[sqlx(rename = "occurredAt")]
    #[serde(rename = "occurredAt")]
    pub occurred_at: NaiveDateTime,
}

// ========== SSP ==========

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct Publisher {
    pub id: String,
    #[sqlx(rename = "userId")]
    #[serde(rename = "userId")]
    pub user_id: String,
    #[sqlx(rename = "siteName")]
    #[serde(rename = "siteName")]
    pub site_name: String,
    #[sqlx(rename = "primaryUrl")]
    #[serde(rename = "primaryUrl")]
    pub primary_url: Option<String>,
    pub category: InventoryCategory,
    #[sqlx(rename = "createdAt")]
    #[serde(rename = "createdAt")]
    pub created_at: NaiveDateTime,
    #[sqlx(rename = "updatedAt")]
    #[serde(rename = "updatedAt")]
    pub updated_at: NaiveDateTime,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct Placement {
    pub id: String,
    #[sqlx(rename = "publisherId")]
    #[serde(rename = "publisherId")]
    pub publisher_id: String,
    pub name: String,
    pub format: AdFormat,
    pub chains: Vec<Chain>,
    pub status: PlacementStatus,
    pub width: Option<i32>,
    pub height: Option<i32>,
    #[sqlx(rename = "floorPriceUsdcCents")]
    #[serde(rename = "floorPriceUsdcCents")]
    pub floor_price_usdc_cents: i32,
    #[sqlx(rename = "createdAt")]
    #[serde(rename = "createdAt")]
    pub created_at: NaiveDateTime,
    #[sqlx(rename = "updatedAt")]
    #[serde(rename = "updatedAt")]
    pub updated_at: NaiveDateTime,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct PublisherWallet {
    pub id: String,
    #[sqlx(rename = "publisherId")]
    #[serde(rename = "publisherId")]
    pub publisher_id: String,
    #[sqlx(rename = "payoutAddress")]
    #[serde(rename = "payoutAddress")]
    pub payout_address: Option<String>,
    #[sqlx(rename = "payoutChain")]
    #[serde(rename = "payoutChain")]
    pub payout_chain: Chain,
    #[sqlx(rename = "payoutNetwork")]
    #[serde(rename = "payoutNetwork")]
    pub payout_network: DepositNetwork,
    #[sqlx(rename = "revShareBps")]
    #[serde(rename = "revShareBps")]
    pub rev_share_bps: i32,
    #[sqlx(rename = "availableUsdcCents")]
    #[serde(rename = "availableUsdcCents")]
    pub available_usdc_cents: i32,
    #[sqlx(rename = "pendingUsdcCents")]
    #[serde(rename = "pendingUsdcCents")]
    pub pending_usdc_cents: i32,
    #[sqlx(rename = "lifetimeEarnedUsdcCents")]
    #[serde(rename = "lifetimeEarnedUsdcCents")]
    pub lifetime_earned_usdc_cents: i32,
    #[sqlx(rename = "lifetimePaidUsdcCents")]
    #[serde(rename = "lifetimePaidUsdcCents")]
    pub lifetime_paid_usdc_cents: i32,
    #[sqlx(rename = "createdAt")]
    #[serde(rename = "createdAt")]
    pub created_at: NaiveDateTime,
    #[sqlx(rename = "updatedAt")]
    #[serde(rename = "updatedAt")]
    pub updated_at: NaiveDateTime,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct PublisherEarning {
    pub id: String,
    #[sqlx(rename = "publisherWalletId")]
    #[serde(rename = "publisherWalletId")]
    pub publisher_wallet_id: String,
    #[sqlx(rename = "placementId")]
    #[serde(rename = "placementId")]
    pub placement_id: Option<String>,
    #[sqlx(rename = "statementId")]
    #[serde(rename = "statementId")]
    pub statement_id: Option<String>,
    pub date: NaiveDate,
    pub impressions: i32,
    pub clicks: i32,
    #[sqlx(rename = "grossUsdcCents")]
    #[serde(rename = "grossUsdcCents")]
    pub gross_usdc_cents: i32,
    #[sqlx(rename = "feeUsdcCents")]
    #[serde(rename = "feeUsdcCents")]
    pub fee_usdc_cents: i32,
    #[sqlx(rename = "netUsdcCents")]
    #[serde(rename = "netUsdcCents")]
    pub net_usdc_cents: i32,
    pub status: EarningStatus,
    #[sqlx(rename = "createdAt")]
    #[serde(rename = "createdAt")]
    pub created_at: NaiveDateTime,
}

#[derive(Debug, Clone, Serialize)]
pub struct EarningWithPlacement {
    #[serde(flatten)]
    pub earning: PublisherEarning,
    pub placement: Option<PlacementBrief>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct PlacementBrief {
    pub id: String,
    pub name: String,
    pub format: AdFormat,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct PublisherStatement {
    pub id: String,
    #[sqlx(rename = "publisherWalletId")]
    #[serde(rename = "publisherWalletId")]
    pub publisher_wallet_id: String,
    #[sqlx(rename = "periodStart")]
    #[serde(rename = "periodStart")]
    pub period_start: NaiveDate,
    #[sqlx(rename = "periodEnd")]
    #[serde(rename = "periodEnd")]
    pub period_end: NaiveDate,
    pub impressions: i32,
    pub clicks: i32,
    #[sqlx(rename = "grossUsdcCents")]
    #[serde(rename = "grossUsdcCents")]
    pub gross_usdc_cents: i32,
    #[sqlx(rename = "feeUsdcCents")]
    #[serde(rename = "feeUsdcCents")]
    pub fee_usdc_cents: i32,
    #[sqlx(rename = "netUsdcCents")]
    #[serde(rename = "netUsdcCents")]
    pub net_usdc_cents: i32,
    pub status: StatementStatus,
    #[sqlx(rename = "createdAt")]
    #[serde(rename = "createdAt")]
    pub created_at: NaiveDateTime,
    #[sqlx(rename = "finalizedAt")]
    #[serde(rename = "finalizedAt")]
    pub finalized_at: Option<NaiveDateTime>,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct Payout {
    pub id: String,
    #[sqlx(rename = "publisherWalletId")]
    #[serde(rename = "publisherWalletId")]
    pub publisher_wallet_id: String,
    #[sqlx(rename = "statementId")]
    #[serde(rename = "statementId")]
    pub statement_id: Option<String>,
    pub chain: Chain,
    pub network: DepositNetwork,
    #[sqlx(rename = "amountUsdcCents")]
    #[serde(rename = "amountUsdcCents")]
    pub amount_usdc_cents: i32,
    #[sqlx(rename = "feeUsdcCents")]
    #[serde(rename = "feeUsdcCents")]
    pub fee_usdc_cents: i32,
    #[sqlx(rename = "toAddress")]
    #[serde(rename = "toAddress")]
    pub to_address: String,
    #[sqlx(rename = "txHash")]
    #[serde(rename = "txHash")]
    pub tx_hash: Option<String>,
    pub status: PayoutStatus,
    #[sqlx(rename = "failureReason")]
    #[serde(rename = "failureReason")]
    pub failure_reason: Option<String>,
    #[sqlx(rename = "initiatedAt")]
    #[serde(rename = "initiatedAt")]
    pub initiated_at: NaiveDateTime,
    #[sqlx(rename = "settledAt")]
    #[serde(rename = "settledAt")]
    pub settled_at: Option<NaiveDateTime>,
}

// ========== Aggregate response shapes ==========

#[derive(Debug, Serialize)]
pub struct WalletPageData {
    pub wallet: Wallet,
    pub transactions: Vec<WalletTransaction>,
}

#[derive(Debug, Serialize)]
pub struct PayoutPageData {
    pub wallet: PublisherWallet,
    pub earnings: Vec<EarningWithPlacement>,
    pub statements: Vec<PublisherStatement>,
    pub payouts: Vec<Payout>,
    #[serde(rename = "earnings30d")]
    pub earnings_30d: EarningsAggregate,
}

#[derive(Debug, Serialize, Default)]
pub struct EarningsAggregate {
    #[serde(rename = "grossUsdcCents")]
    pub gross_usdc_cents: i64,
    #[serde(rename = "netUsdcCents")]
    pub net_usdc_cents: i64,
    pub impressions: i64,
    pub clicks: i64,
}
