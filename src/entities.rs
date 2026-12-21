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
    #[sqlx(rename = "defaultAdvertiserId")]
    #[serde(rename = "defaultAdvertiserId")]
    pub default_advertiser_id: Option<String>,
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
    /// ACTIVE or ARCHIVED.
    pub status: String,
    pub timezone: Option<String>,
    #[sqlx(rename = "websiteUrl")]
    #[serde(rename = "websiteUrl")]
    pub website_url: Option<String>,
    #[sqlx(rename = "contactEmail")]
    #[serde(rename = "contactEmail")]
    pub contact_email: Option<String>,
    #[sqlx(rename = "telegramHandle")]
    #[serde(rename = "telegramHandle")]
    pub telegram_handle: Option<String>,
    #[sqlx(rename = "discordHandle")]
    #[serde(rename = "discordHandle")]
    pub discord_handle: Option<String>,
    #[sqlx(rename = "businessType")]
    #[serde(rename = "businessType")]
    pub business_type: Option<String>,
    #[sqlx(rename = "onboardedAt")]
    #[serde(rename = "onboardedAt")]
    pub onboarded_at: Option<NaiveDateTime>,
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
    #[sqlx(rename = "budgetMicros")]
    #[serde(rename = "budgetMicros")]
    pub budget_micros: i64,
    #[sqlx(rename = "reservedMicros")]
    #[serde(rename = "reservedMicros")]
    pub reserved_micros: i64,
    #[sqlx(rename = "spentMicros")]
    #[serde(rename = "spentMicros")]
    pub spent_micros: i64,
    #[sqlx(rename = "dailyCapMicros")]
    #[serde(rename = "dailyCapMicros")]
    pub daily_cap_micros: Option<i64>,
    #[sqlx(rename = "bidMicros")]
    #[serde(rename = "bidMicros")]
    pub bid_micros: i64,
    #[sqlx(rename = "frequencyCapPerUser")]
    #[serde(rename = "frequencyCapPerUser")]
    pub frequency_cap_per_user: Option<i32>,
    #[sqlx(rename = "frequencyCapHours")]
    #[serde(rename = "frequencyCapHours")]
    pub frequency_cap_hours: Option<i32>,
    #[sqlx(rename = "startDate")]
    #[serde(rename = "startDate")]
    pub start_date: NaiveDateTime,
    #[sqlx(rename = "endDate")]
    #[serde(rename = "endDate")]
    pub end_date: Option<NaiveDateTime>,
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
    #[sqlx(rename = "bidMicros")]
    #[serde(rename = "bidMicros")]
    pub bid_micros: i64,
    #[sqlx(rename = "pricingModel")]
    #[serde(rename = "pricingModel")]
    pub pricing_model: PricingModel,
    #[sqlx(rename = "bidStrategy")]
    #[serde(rename = "bidStrategy")]
    pub bid_strategy: BidStrategy,
    #[sqlx(rename = "dailyCapMicros")]
    #[serde(rename = "dailyCapMicros")]
    pub daily_cap_micros: Option<i64>,
    #[sqlx(rename = "startDate")]
    #[serde(rename = "startDate")]
    pub start_date: Option<NaiveDateTime>,
    #[sqlx(rename = "endDate")]
    #[serde(rename = "endDate")]
    pub end_date: Option<NaiveDateTime>,
    #[sqlx(rename = "audienceId")]
    #[serde(rename = "audienceId")]
    pub audience_id: Option<String>,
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
    pub geos: Vec<String>,
    #[sqlx(rename = "deviceTypes")]
    #[serde(rename = "deviceTypes")]
    pub device_types: Vec<DeviceType>,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct Targeting {
    pub id: String,
    #[sqlx(rename = "campaignId")]
    #[serde(rename = "campaignId")]
    pub campaign_id: String,
    pub geos: Vec<String>,
    #[sqlx(rename = "deviceTypes")]
    #[serde(rename = "deviceTypes")]
    pub device_types: Vec<DeviceType>,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct Creative {
    pub id: String,
    #[sqlx(rename = "campaignId")]
    #[serde(rename = "campaignId")]
    pub campaign_id: String,
    /// The ad group it belongs to; `None` serves in every ad group of the campaign (audit #23).
    #[sqlx(rename = "adGroupId")]
    #[serde(rename = "adGroupId")]
    pub ad_group_id: Option<String>,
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
    /// Native ads only (audit #26).
    pub headline: Option<String>,
    pub description: Option<String>,
    #[sqlx(rename = "ctaText")]
    #[serde(rename = "ctaText")]
    pub cta_text: Option<String>,
    #[sqlx(rename = "brandName")]
    #[serde(rename = "brandName")]
    pub brand_name: Option<String>,
    #[sqlx(rename = "logoUrl")]
    #[serde(rename = "logoUrl")]
    pub logo_url: Option<String>,
    /// Varaads review (audit #29). Only APPROVED creatives may serve.
    #[sqlx(rename = "reviewStatus")]
    #[serde(rename = "reviewStatus")]
    pub review_status: crate::enums::CreativeReviewStatus,
    #[sqlx(rename = "reviewedAt")]
    #[serde(rename = "reviewedAt")]
    pub reviewed_at: Option<NaiveDateTime>,
    /// Admin user id: kept for the audit trail, never sent to advertisers.
    #[sqlx(rename = "reviewedBy")]
    #[serde(skip)]
    pub reviewed_by: Option<String>,
    #[sqlx(rename = "rejectionReason")]
    #[serde(rename = "rejectionReason")]
    pub rejection_reason: Option<String>,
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
    pub name: Option<String>,
    #[sqlx(rename = "folderId")]
    #[serde(rename = "folderId")]
    pub folder_id: Option<String>,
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
pub struct MetricDaily {
    pub id: String,
    #[sqlx(rename = "campaignId")]
    #[serde(rename = "campaignId")]
    pub campaign_id: String,
    pub date: NaiveDate,
    pub impressions: i32,
    pub clicks: i32,
    pub conversions: i32,
    #[sqlx(rename = "spendMicros")]
    #[serde(rename = "spendMicros")]
    pub spend_micros: i64,
}

// ========== Wallet (advertiser) ==========

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct Wallet {
    pub id: String,
    /// The user who owns this wallet (shared by all their accounts).
    #[sqlx(rename = "userId")]
    #[serde(rename = "userId")]
    pub user_id: String,
    pub currency: String,
    /// Pre-multi-account link; kept until the cleanup migration.
    #[sqlx(rename = "advertiserId")]
    #[serde(skip)]
    pub advertiser_id: Option<String>,
    #[sqlx(rename = "balanceMicros")]
    #[serde(rename = "balanceMicros")]
    pub balance_micros: i64,
    #[sqlx(rename = "pendingMicros")]
    #[serde(rename = "pendingMicros")]
    pub pending_micros: i64,
    #[sqlx(rename = "reservedMicros")]
    #[serde(rename = "reservedMicros")]
    pub reserved_micros: i64,
    #[sqlx(rename = "totalDepositedMicros")]
    #[serde(rename = "totalDepositedMicros")]
    pub total_deposited_micros: i64,
    #[sqlx(rename = "totalSpentMicros")]
    #[serde(rename = "totalSpentMicros")]
    pub total_spent_micros: i64,
    #[sqlx(rename = "createdAt")]
    #[serde(rename = "createdAt")]
    pub created_at: NaiveDateTime,
    #[sqlx(rename = "updatedAt")]
    #[serde(rename = "updatedAt")]
    pub updated_at: NaiveDateTime,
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
    #[sqlx(rename = "amountMicros")]
    #[serde(rename = "amountMicros")]
    pub amount_micros: i64,
    pub description: String,
    pub source: String,
    pub reference: Option<String>,
    #[sqlx(rename = "occurredAt")]
    #[serde(rename = "occurredAt")]
    pub occurred_at: NaiveDateTime,
    /// The advertising account a hold, spend or release belongs to.
    #[sqlx(rename = "advertiserId")]
    #[serde(rename = "advertiserId")]
    pub advertiser_id: Option<String>,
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
    pub status: PlacementStatus,
    pub width: Option<i32>,
    pub height: Option<i32>,
    #[sqlx(rename = "floorCpmMicros")]
    #[serde(rename = "floorCpmMicros")]
    pub floor_cpm_micros: i64,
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
    #[sqlx(rename = "revShareBps")]
    #[serde(rename = "revShareBps")]
    pub rev_share_bps: i32,
    #[sqlx(rename = "availableMicros")]
    #[serde(rename = "availableMicros")]
    pub available_micros: i64,
    #[sqlx(rename = "pendingMicros")]
    #[serde(rename = "pendingMicros")]
    pub pending_micros: i64,
    #[sqlx(rename = "lifetimeEarnedMicros")]
    #[serde(rename = "lifetimeEarnedMicros")]
    pub lifetime_earned_micros: i64,
    #[sqlx(rename = "lifetimePaidMicros")]
    #[serde(rename = "lifetimePaidMicros")]
    pub lifetime_paid_micros: i64,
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
    #[sqlx(rename = "grossMicros")]
    #[serde(rename = "grossMicros")]
    pub gross_micros: i64,
    #[sqlx(rename = "feeMicros")]
    #[serde(rename = "feeMicros")]
    pub fee_micros: i64,
    #[sqlx(rename = "netMicros")]
    #[serde(rename = "netMicros")]
    pub net_micros: i64,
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
    #[sqlx(rename = "grossMicros")]
    #[serde(rename = "grossMicros")]
    pub gross_micros: i64,
    #[sqlx(rename = "feeMicros")]
    #[serde(rename = "feeMicros")]
    pub fee_micros: i64,
    #[sqlx(rename = "netMicros")]
    #[serde(rename = "netMicros")]
    pub net_micros: i64,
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
    #[sqlx(rename = "amountMicros")]
    #[serde(rename = "amountMicros")]
    pub amount_micros: i64,
    #[sqlx(rename = "feeMicros")]
    #[serde(rename = "feeMicros")]
    pub fee_micros: i64,
    pub reference: Option<String>,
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
    #[serde(rename = "grossMicros")]
    pub gross_micros: i64,
    #[serde(rename = "netMicros")]
    pub net_micros: i64,
    pub impressions: i64,
    pub clicks: i64,
}
