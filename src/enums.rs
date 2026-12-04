//! The package's closed sets, with the PHP twin's stored values.

use laravel::prelude::*;
use money_for_rust_laravel::{Currency, Discount, Money, MoneyError, Percentage};
use package_toolkit_for_rust_laravel::translation;
use serde::{Deserialize, Serialize};

/// How a coupon's value applies to a price (the `type` column). The discount math itself is
/// money's: [`to_discount`](Self::to_discount) turns a stored value into a money [`Discount`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum DiscountType {
    /// Subtract a fixed amount, stored as minor units of the coupon's (required) currency.
    #[default]
    Fixed,
    /// Subtract a percentage of the price, stored in basis points (2500 = 25 %).
    Percentage,
    /// A marker carrying free-shipping intent: it discounts nothing from the price, and the host
    /// zeroes its own shipping total when a redemption reports free shipping.
    FreeShipping,
}

impl DiscountType {
    /// Every type, in declaration order.
    pub const ALL: [Self; 3] = [Self::Fixed, Self::Percentage, Self::FreeShipping];

    /// The stored value (`fixed`, `percentage`, `free_shipping`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Fixed => "fixed",
            Self::Percentage => "percentage",
            Self::FreeShipping => "free_shipping",
        }
    }

    /// The money [`Discount`] for a stored coupon `value`: minor units of `currency` for a fixed
    /// coupon, basis points for a percentage (ignored for free shipping), capped at `cap`.
    ///
    /// # Errors
    ///
    /// A negative fixed amount or cap, or a percentage outside 0–100 %.
    pub fn to_discount(self, value: i64, currency: &Currency, cap: Option<&Money>) -> Result<Discount, MoneyError> {
        let discount = match self {
            Self::Fixed => Discount::fixed(Money::of_minor(value, currency)?)?,
            Self::Percentage => Discount::percentage(Percentage::from_basis_points(value)?)?,
            Self::FreeShipping => Discount::free_shipping(),
        };
        match cap {
            Some(cap) => discount.capped_at(cap.clone()),
            None => Ok(discount),
        }
    }

    /// A short, translated label for admin UIs (`coupons::messages.type.<value>.label`).
    #[must_use]
    pub fn label(self) -> String {
        translation::trans(&format!("coupons::messages.type.{}.label", self.as_str()))
    }

    /// A translated description of what the type does.
    #[must_use]
    pub fn description(self) -> String {
        translation::trans(&format!("coupons::messages.type.{}.description", self.as_str()))
    }

    /// Whether the type needs a value: free shipping carries none.
    #[must_use]
    pub const fn requires_value(self) -> bool {
        !matches!(self, Self::FreeShipping)
    }
}

impl std::fmt::Display for DiscountType {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Why a redemption is refused, in the order the checks run. Each maps to an error variant and
/// to a translated message (`coupons::messages.<value>`), so redemption, `check()`, the
/// validation rule and `CouponRedemptionFailed` share one vocabulary.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RedemptionFailureReason {
    /// No live coupon holds the code.
    NotFound,
    /// The coupon is locked to another currency.
    CurrencyMismatch,
    /// The price is below the minimum spend.
    MinimumSpendNotMet,
    /// The coupon is inactive or past its expiry.
    Expired,
    /// The global usage cap is reached.
    AtMaxUsage,
    /// The per-redeemer cap is reached.
    AlreadyRedeemed,
}

impl RedemptionFailureReason {
    /// Every reason, in check order.
    pub const ALL: [Self; 6] = [
        Self::NotFound,
        Self::CurrencyMismatch,
        Self::MinimumSpendNotMet,
        Self::Expired,
        Self::AtMaxUsage,
        Self::AlreadyRedeemed,
    ];

    /// The value (`not_found`, `currency_mismatch`, …).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotFound => "not_found",
            Self::CurrencyMismatch => "currency_mismatch",
            Self::MinimumSpendNotMet => "minimum_spend_not_met",
            Self::Expired => "expired",
            Self::AtMaxUsage => "at_max_usage",
            Self::AlreadyRedeemed => "already_redeemed",
        }
    }

    /// The translation key of the user-facing message (`coupons::messages.not_found`).
    #[must_use]
    pub fn translation_key(self) -> String {
        format!("coupons::messages.{}", self.as_str())
    }

    /// The user-facing message in the current locale, with `:code` replaced.
    #[must_use]
    pub fn message(self, code: &str) -> String {
        translation::trans_with(&self.translation_key(), &[("code", code)])
    }
}

impl std::fmt::Display for RedemptionFailureReason {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}
