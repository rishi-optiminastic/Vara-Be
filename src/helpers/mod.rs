pub mod ads;
pub mod advertiser;
pub mod creatives;
pub mod money;
pub mod publisher;
pub mod publisher_wallet;
pub mod sepolia;
pub mod validation;
pub mod wallet;
pub mod wallet_escrow;
pub mod wallet_hash;

pub fn cuid() -> String {
    cuid::cuid().expect("failed to generate cuid")
}
