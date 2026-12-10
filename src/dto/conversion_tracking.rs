//! Varaads has no conversion pixel or conversion events yet, so a conversion
//! can't be counted, charged or optimised. Until it does, pay-per-conversion
//! pricing (CPA) and conversion-based bid strategies are refused. The
//! frontend hides the same options (Vara lib/conversionTracking.ts).

use crate::dto::ensure;
use crate::enums::{BidStrategy, PricingModel};
use crate::error::AppResult;

pub const CONVERSION_TRACKING_READY: bool = false;

pub const CPA_UNAVAILABLE_ERROR: &str =
    "Pay per conversion (CPA) isn't available yet: conversion tracking is coming. Use CPM or CPC.";
pub const STRATEGY_UNAVAILABLE_ERROR: &str =
    "Conversion-based bidding isn't available yet: conversion tracking is coming. Use Manual or Auto.";

/// Refuses conversion pricing or bidding while tracking isn't ready.
/// `None` means the request doesn't change that field.
pub fn ensure_offerable(pricing: Option<PricingModel>, strategy: Option<BidStrategy>) -> AppResult<()> {
    if CONVERSION_TRACKING_READY {
        return Ok(());
    }
    ensure(!matches!(pricing, Some(PricingModel::Cpa)), CPA_UNAVAILABLE_ERROR)?;
    ensure(
        !matches!(strategy, Some(BidStrategy::MaxConversions | BidStrategy::TargetCpa)),
        STRATEGY_UNAVAILABLE_ERROR,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn click_and_impression_pricing_are_offered() {
        for p in [PricingModel::Cpm, PricingModel::Cpc] {
            for s in [BidStrategy::Manual, BidStrategy::Auto] {
                assert!(ensure_offerable(Some(p), Some(s)).is_ok());
            }
        }
        assert!(ensure_offerable(None, None).is_ok());
    }

    #[test]
    fn conversion_options_are_refused_until_tracking_exists() {
        assert!(ensure_offerable(Some(PricingModel::Cpa), None).is_err());
        assert!(ensure_offerable(None, Some(BidStrategy::MaxConversions)).is_err());
        assert!(ensure_offerable(None, Some(BidStrategy::TargetCpa)).is_err());
    }
}
