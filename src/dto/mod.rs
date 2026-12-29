pub mod ad;
pub mod ad_group;
pub mod asset;
pub mod asset_assignment;
pub mod asset_library;
pub mod assistant;
pub mod audience;
pub mod campaign;
pub mod campaign_creative;
pub mod campaign_rules;
pub mod conversion_tracking;
pub mod payment_profile;
pub mod ssp_site;
pub mod creative;
pub mod early_access;
pub mod geo;
pub mod onboarding;
pub mod ledger;
pub mod payment;
pub mod payout;
pub mod placement;
pub mod targeting;

use crate::error::AppError;

pub fn require<T>(opt: Option<T>, msg: &str) -> Result<T, AppError> {
    opt.ok_or_else(|| AppError::Validation(msg.to_string()))
}

pub fn ensure(cond: bool, msg: &str) -> Result<(), AppError> {
    if cond {
        Ok(())
    } else {
        Err(AppError::Validation(msg.to_string()))
    }
}
pub mod creative_content;
pub mod campaign_draft;
pub mod billing;
pub mod creative_review;
