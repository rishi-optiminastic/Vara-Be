use serde::Deserialize;

use crate::dto::ensure;
use crate::enums::CreativeReviewStatus;
use crate::error::AppResult;

pub const MIN_REASON_CHARS: usize = 5;
pub const MAX_REASON_CHARS: usize = 500;

/// An admin's decision on one creative (audit #29).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewDecision {
    pub decision: CreativeReviewStatus,
    #[serde(default)]
    pub reason: Option<String>,
}

impl ReviewDecision {
    /// The reason to store: required (5-500 chars) for a rejection, none for an approval.
    pub fn validate(&self) -> AppResult<Option<String>> {
        match self.decision {
            CreativeReviewStatus::Approved => Ok(None),
            CreativeReviewStatus::Rejected => {
                let reason = self.reason.as_deref().unwrap_or_default().trim().to_string();
                let len = reason.chars().count();
                ensure(len >= MIN_REASON_CHARS, "Tell the advertiser why the ad was rejected")?;
                ensure(len <= MAX_REASON_CHARS, "Keep the reason under 500 characters")?;
                Ok(Some(reason))
            }
            CreativeReviewStatus::PendingReview => {
                ensure(false, "Choose Approve or Reject").map(|_| None)
            }
        }
    }
}

/// `?status=` of the review queue; defaults to the pending ads.
#[derive(Debug, Default, Deserialize)]
pub struct ReviewQuery {
    #[serde(default)]
    pub status: Option<CreativeReviewStatus>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(decision: CreativeReviewStatus, reason: Option<&str>) -> ReviewDecision {
        ReviewDecision { decision, reason: reason.map(str::to_string) }
    }

    #[test]
    fn reject_needs_a_reason_and_approve_drops_it() {
        assert_eq!(d(CreativeReviewStatus::Approved, Some("ignored")).validate().unwrap(), None);
        assert!(d(CreativeReviewStatus::Rejected, None).validate().is_err());
        assert!(d(CreativeReviewStatus::Rejected, Some("  no ")).validate().is_err());
        assert_eq!(
            d(CreativeReviewStatus::Rejected, Some(" Image is blurry ")).validate().unwrap(),
            Some("Image is blurry".into())
        );
        assert!(d(CreativeReviewStatus::Rejected, Some(&"x".repeat(501))).validate().is_err());
        assert!(d(CreativeReviewStatus::PendingReview, None).validate().is_err());
    }
}
