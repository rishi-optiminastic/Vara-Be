use serde::{Deserialize, Serialize};
use sqlx::postgres::{PgArgumentBuffer, PgHasArrayType, PgTypeInfo, PgValueRef};
use sqlx::{Decode, Encode, Postgres, Type};

// Postgres enum types created by Prisma keep their CamelCase exactly
// (e.g. `"Vertical"`). sqlx resolves an enum's OID via `SELECT $1::regtype::oid`,
// which lowercases unquoted identifiers — so on the *encode* side we need the
// quoted form (`"Vertical"`) so postgres preserves the case during regtype
// resolution. On the *decode* side, however, postgres returns the typname
// without quotes (`Vertical`), so the compatibility check has to accept both.
//
// This means we can't use the `#[derive(Type)]` macro — it generates a single
// `Type::type_info()` whose name is used both for encode resolution and for
// the equality-based `compatible(ty)` default. We hand-roll Type/Encode/Decode
// instead so the two sides can disagree.
macro_rules! pg_enum {
    (
        $name:ident,
        $unquoted:literal,
        $quoted:literal,
        $unquoted_array:literal,
        $quoted_array:literal,
        [$($variant:ident => $sql:literal),* $(,)?]
    ) => {
        // Per-variant `#[serde(rename = $sql)]` keeps the SQL token as the
        // single source of truth for both Postgres and JSON. Don't switch to
        // `rename_all = "SCREAMING_SNAKE_CASE"`: variants like `Headline1`
        // serialize to `HEADLINE1` (no underscore before the digit) but the
        // SQL/JSON wire form is `HEADLINE_1`, so they wouldn't roundtrip and
        // the JSON extractor fails the request as 422.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        pub enum $name {
            $(
                #[serde(rename = $sql)]
                $variant,
            )*
        }

        impl $name {
            #[allow(dead_code)]
            pub fn as_str(&self) -> &'static str {
                match self {
                    $(Self::$variant => $sql,)*
                }
            }

            #[allow(dead_code)]
            pub fn from_pg(s: &str) -> Result<Self, String> {
                match s {
                    $($sql => Ok(Self::$variant),)*
                    other => Err(format!(concat!("unknown ", stringify!($name), " variant: {}"), other)),
                }
            }
        }

        impl Type<Postgres> for $name {
            fn type_info() -> PgTypeInfo {
                PgTypeInfo::with_name($quoted)
            }
            fn compatible(ty: &PgTypeInfo) -> bool {
                *ty == PgTypeInfo::with_name($unquoted)
                    || *ty == PgTypeInfo::with_name($quoted)
            }
        }

        impl<'q> Encode<'q, Postgres> for $name {
            fn encode_by_ref(&self, buf: &mut PgArgumentBuffer) -> sqlx::encode::IsNull {
                <&str as Encode<Postgres>>::encode(self.as_str(), buf)
            }
        }

        impl<'r> Decode<'r, Postgres> for $name {
            fn decode(value: PgValueRef<'r>) -> Result<Self, sqlx::error::BoxDynError> {
                let s = <&str as Decode<Postgres>>::decode(value)?;
                Self::from_pg(s).map_err(Into::into)
            }
        }

        impl PgHasArrayType for $name {
            fn array_type_info() -> PgTypeInfo {
                PgTypeInfo::with_name($quoted_array)
            }
            fn array_compatible(ty: &PgTypeInfo) -> bool {
                *ty == PgTypeInfo::with_name($unquoted_array)
                    || *ty == PgTypeInfo::with_name($quoted_array)
            }
        }
    };
}

pg_enum!(Chain, "Chain", "\"Chain\"", "_Chain", "\"_Chain\"", [
    Ethereum => "ETHEREUM",
    Polygon => "POLYGON",
    Solana => "SOLANA",
    Base => "BASE",
    Arbitrum => "ARBITRUM",
    Optimism => "OPTIMISM",
    Bsc => "BSC",
    Avalanche => "AVALANCHE",
]);

pg_enum!(Vertical, "Vertical", "\"Vertical\"", "_Vertical", "\"_Vertical\"", [
    TokenLaunch => "TOKEN_LAUNCH",
    NftDrop => "NFT_DROP",
    Defi => "DEFI",
    DappGrowth => "DAPP_GROWTH",
    Other => "OTHER",
]);

pg_enum!(CampaignStatus, "CampaignStatus", "\"CampaignStatus\"", "_CampaignStatus", "\"_CampaignStatus\"", [
    Draft => "DRAFT",
    Active => "ACTIVE",
    Paused => "PAUSED",
    Ended => "ENDED",
]);

pg_enum!(Objective, "Objective", "\"Objective\"", "_Objective", "\"_Objective\"", [
    Awareness => "AWARENESS",
    WalletConnects => "WALLET_CONNECTS",
    OnChainConversion => "ON_CHAIN_CONVERSION",
    TokenHolders => "TOKEN_HOLDERS",
]);

pg_enum!(PricingModel, "PricingModel", "\"PricingModel\"", "_PricingModel", "\"_PricingModel\"", [
    Cpm => "CPM",
    Cpc => "CPC",
    Cpa => "CPA",
]);

pg_enum!(BidStrategy, "BidStrategy", "\"BidStrategy\"", "_BidStrategy", "\"_BidStrategy\"", [
    Manual => "MANUAL",
    Auto => "AUTO",
    MaxConversions => "MAX_CONVERSIONS",
    TargetCpa => "TARGET_CPA",
]);

pg_enum!(Pacing, "Pacing", "\"Pacing\"", "_Pacing", "\"_Pacing\"", [
    Standard => "STANDARD",
    Accelerated => "ACCELERATED",
    Even => "EVEN",
]);

pg_enum!(CreativeFormat, "CreativeFormat", "\"CreativeFormat\"", "_CreativeFormat", "\"_CreativeFormat\"", [
    Banner => "BANNER",
    Html5 => "HTML5",
    Video => "VIDEO",
    Native => "NATIVE",
]);

pg_enum!(DeviceType, "DeviceType", "\"DeviceType\"", "_DeviceType", "\"_DeviceType\"", [
    Desktop => "DESKTOP",
    Mobile => "MOBILE",
]);

pg_enum!(AttrEventType, "AttrEventType", "\"AttrEventType\"", "_AttrEventType", "\"_AttrEventType\"", [
    Impression => "IMPRESSION",
    Click => "CLICK",
    WalletConnect => "WALLET_CONNECT",
    OnChainConv => "ON_CHAIN_CONV",
]);

pg_enum!(DepositNetwork, "DepositNetwork", "\"DepositNetwork\"", "_DepositNetwork", "\"_DepositNetwork\"", [
    Mainnet => "MAINNET",
    Sepolia => "SEPOLIA",
]);

pg_enum!(DepositStatus, "DepositStatus", "\"DepositStatus\"", "_DepositStatus", "\"_DepositStatus\"", [
    Pending => "PENDING",
    Confirmed => "CONFIRMED",
    Failed => "FAILED",
]);

pg_enum!(WalletTxType, "WalletTxType", "\"WalletTxType\"", "_WalletTxType", "\"_WalletTxType\"", [
    Deposit => "DEPOSIT",
    AdSpend => "AD_SPEND",
    Refund => "REFUND",
    Withdrawal => "WITHDRAWAL",
]);

pg_enum!(WalletTxStatus, "WalletTxStatus", "\"WalletTxStatus\"", "_WalletTxStatus", "\"_WalletTxStatus\"", [
    Pending => "PENDING",
    Completed => "COMPLETED",
    Failed => "FAILED",
]);

pg_enum!(PlacementStatus, "PlacementStatus", "\"PlacementStatus\"", "_PlacementStatus", "\"_PlacementStatus\"", [
    Draft => "DRAFT",
    Live => "LIVE",
    Paused => "PAUSED",
]);

pg_enum!(AdFormat, "AdFormat", "\"AdFormat\"", "_AdFormat", "\"_AdFormat\"", [
    Banner => "BANNER",
    Native => "NATIVE",
    Interstitial => "INTERSTITIAL",
    WalletContextual => "WALLET_CONTEXTUAL",
    Video => "VIDEO",
]);

pg_enum!(InventoryCategory, "InventoryCategory", "\"InventoryCategory\"", "_InventoryCategory", "\"_InventoryCategory\"", [
    Defi => "DEFI",
    Nft => "NFT",
    Gaming => "GAMING",
    News => "NEWS",
    Social => "SOCIAL",
    Tools => "TOOLS",
    Other => "OTHER",
]);

pg_enum!(EarningStatus, "EarningStatus", "\"EarningStatus\"", "_EarningStatus", "\"_EarningStatus\"", [
    Pending => "PENDING",
    Cleared => "CLEARED",
    Paid => "PAID",
    Reversed => "REVERSED",
]);

pg_enum!(StatementStatus, "StatementStatus", "\"StatementStatus\"", "_StatementStatus", "\"_StatementStatus\"", [
    Open => "OPEN",
    Finalized => "FINALIZED",
    Paid => "PAID",
]);

pg_enum!(PayoutStatus, "PayoutStatus", "\"PayoutStatus\"", "_PayoutStatus", "\"_PayoutStatus\"", [
    Pending => "PENDING",
    Submitted => "SUBMITTED",
    Confirmed => "CONFIRMED",
    Failed => "FAILED",
]);

// ===================== Multi-format ads =====================

pg_enum!(AdType, "AdType", "\"AdType\"", "_AdType", "\"_AdType\"", [
    StaticDisplay => "STATIC_DISPLAY",
    ResponsiveDisplay => "RESPONSIVE_DISPLAY",
    VideoInStream => "VIDEO_IN_STREAM",
    VideoOutstream => "VIDEO_OUTSTREAM",
    VideoRewarded => "VIDEO_REWARDED",
    Native => "NATIVE",
    AppInstall => "APP_INSTALL",
    Interstitial => "INTERSTITIAL",
    Html5 => "HTML5",
    WalletContextual => "WALLET_CONTEXTUAL",
    TokenGated => "TOKEN_GATED",
    CatalogNft => "CATALOG_NFT",
]);

pg_enum!(AdStatus, "AdStatus", "\"AdStatus\"", "_AdStatus", "\"_AdStatus\"", [
    Draft => "DRAFT",
    InReview => "IN_REVIEW",
    Active => "ACTIVE",
    Paused => "PAUSED",
    Rejected => "REJECTED",
    Archived => "ARCHIVED",
]);

pg_enum!(AssetType, "AssetType", "\"AssetType\"", "_AssetType", "\"_AssetType\"", [
    Image => "IMAGE",
    Video => "VIDEO",
    Headline => "HEADLINE",
    LongHeadline => "LONG_HEADLINE",
    Description => "DESCRIPTION",
    Logo => "LOGO",
    HtmlBundle => "HTML_BUNDLE",
    CallToAction => "CALL_TO_ACTION",
    ClickUrl => "CLICK_URL",
    ProductFeedItem => "PRODUCT_FEED_ITEM",
]);

pg_enum!(AssetStatus, "AssetStatus", "\"AssetStatus\"", "_AssetStatus", "\"_AssetStatus\"", [
    PendingReview => "PENDING_REVIEW",
    Approved => "APPROVED",
    Rejected => "REJECTED",
    Archived => "ARCHIVED",
]);

pg_enum!(AssetRole, "AssetRole", "\"AssetRole\"", "_AssetRole", "\"_AssetRole\"", [
    PrimaryImage => "PRIMARY_IMAGE",
    SquareImage => "SQUARE_IMAGE",
    PortraitImage => "PORTRAIT_IMAGE",
    Logo => "LOGO",
    VideoFile => "VIDEO_FILE",
    CompanionBanner => "COMPANION_BANNER",
    Headline1 => "HEADLINE_1",
    Headline2 => "HEADLINE_2",
    Headline3 => "HEADLINE_3",
    Headline4 => "HEADLINE_4",
    Headline5 => "HEADLINE_5",
    LongHeadline => "LONG_HEADLINE",
    Description1 => "DESCRIPTION_1",
    Description2 => "DESCRIPTION_2",
    Description3 => "DESCRIPTION_3",
    Cta => "CTA",
    HtmlBundle => "HTML_BUNDLE",
]);
