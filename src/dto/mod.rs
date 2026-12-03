pub mod ad;
pub mod ad_group;
pub mod asset;
pub mod audience;
pub mod campaign;
pub mod creative;
pub mod early_access;
pub mod onboarding;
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
