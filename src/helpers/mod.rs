pub mod ad_code;
pub mod ads;
pub mod advertiser;
pub mod asset_assignment;
pub mod campaign_creatives;
pub mod creative_insert;
pub mod creatives;
pub mod media;
pub mod money;
pub mod publisher;
pub mod publisher_wallet;
pub mod validation;
pub mod wallet;
pub mod wallet_escrow;
pub mod wizard_ad_group;

pub fn cuid() -> String {
    cuid::cuid().expect("failed to generate cuid")
}
