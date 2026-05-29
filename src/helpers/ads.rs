//! Per-ad-type business rules: which `AssetRole`s an `AdType` accepts, and
//! whether a given asset link set meets the minimum-viability bar so the ad
//! is allowed to enter the auction. Centralized here so the DTO validators,
//! handlers, and the eventual ad-review pipeline all agree on the rules.

use crate::enums::{AdType, AssetRole};

pub struct RoleSpec {
    pub allowed_roles: &'static [AssetRole],
}

pub fn spec(ad_type: AdType) -> RoleSpec {
    use AssetRole::*;
    let allowed: &'static [AssetRole] = match ad_type {
        AdType::StaticDisplay | AdType::Html5 | AdType::Interstitial => {
            &[PrimaryImage, HtmlBundle, Logo]
        }
        AdType::ResponsiveDisplay => &[
            PrimaryImage,
            SquareImage,
            PortraitImage,
            Logo,
            Headline1,
            Headline2,
            Headline3,
            Headline4,
            Headline5,
            LongHeadline,
            Description1,
            Description2,
            Description3,
            Cta,
        ],
        AdType::VideoInStream | AdType::VideoOutstream | AdType::VideoRewarded => {
            &[VideoFile, CompanionBanner, Headline1, Description1, Cta, Logo]
        }
        AdType::Native => {
            &[PrimaryImage, Logo, Headline1, LongHeadline, Description1, Cta]
        }
        AdType::AppInstall => {
            &[PrimaryImage, SquareImage, Logo, Headline1, Description1, Cta]
        }
        AdType::WalletContextual | AdType::TokenGated => {
            &[PrimaryImage, Headline1, Description1, Cta, Logo]
        }
        AdType::CatalogNft => &[PrimaryImage, SquareImage, Logo, Headline1, Description1, Cta],
    };
    RoleSpec { allowed_roles: allowed }
}

pub fn role_allowed(ad_type: AdType, role: AssetRole) -> bool {
    spec(ad_type).allowed_roles.contains(&role)
}

/// Whether the supplied set of roles satisfies the per-format minimum mix.
/// Used to set `Ad.hasMinAssets` and gate serving. Mirrors Google Ads'
/// "needs more assets" warnings without enforcing the full optimization
/// score — that's a future enhancement.
pub fn meets_minimum_mix(ad_type: AdType, roles: &[AssetRole]) -> bool {
    use AssetRole::*;
    // Plain linear scan — AssetRole isn't Hash, and a 17-variant enum is
    // small enough that the constant-factor of a HashMap wouldn't help anyway.
    let count = |target: AssetRole| roles.iter().filter(|r| **r == target).count();
    let headline_count = [Headline1, Headline2, Headline3, Headline4, Headline5]
        .iter()
        .filter(|h| count(**h) > 0)
        .count();
    let description_count = [Description1, Description2, Description3]
        .iter()
        .filter(|d| count(**d) > 0)
        .count();

    match ad_type {
        AdType::StaticDisplay | AdType::Interstitial => count(PrimaryImage) >= 1,
        AdType::Html5 => count(HtmlBundle) >= 1,
        AdType::ResponsiveDisplay => {
            count(PrimaryImage) >= 1
                && count(SquareImage) >= 1
                && count(Logo) >= 1
                && headline_count >= 2
                && description_count >= 1
        }
        AdType::VideoInStream | AdType::VideoOutstream | AdType::VideoRewarded => {
            count(VideoFile) >= 1
        }
        AdType::Native => {
            count(PrimaryImage) >= 1 && headline_count >= 1 && description_count >= 1
        }
        AdType::AppInstall => {
            count(PrimaryImage) >= 1 && headline_count >= 1 && description_count >= 1
        }
        AdType::WalletContextual | AdType::TokenGated => {
            count(PrimaryImage) >= 1 && headline_count >= 1
        }
        AdType::CatalogNft => count(PrimaryImage) >= 1 && headline_count >= 1,
    }
}
