//! The one place that decides whether a coupon can be redeemed (the PHP `RedemptionGuard`):
//! redemption, `check()`, the validation rule and `Coupon::is_redeemable_by` share it, so they
//! never drift apart.

use money_for_rust_laravel::Money;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::config::CouponsConfig;
use crate::enums::RedemptionFailureReason;
use crate::error::{CouponsError, Result};
use crate::models::Coupon;
use crate::models::coupon_redemption::redeemer_key;

/// Refuses a named redeemer whose key doesn't fit the build's redemption columns while redeemers
/// are tracked ([`CouponsError::UnsupportedKey`]), whatever the coupon's per-redeemer cap: `check()`
/// never calls a redemption that would fail redeemable.
pub(crate) fn assert_redeemer(redeemer: Option<&ModelRef>) -> Result<()> {
    if let Some(redeemer) = redeemer
        && CouponsConfig::current()?.track_redeemers
    {
        redeemer_key(redeemer)?;
    }
    Ok(())
}

/// The first failing reason in canonical order, or `None` when the coupon is redeemable. No
/// price skips the currency and minimum-spend checks; no redeemer skips the per-redeemer cap. A
/// pruned coupon reports [`RedemptionFailureReason::NotFound`] first.
pub(crate) async fn first_failure(
    coupon: &Coupon,
    price: Option<&Money>,
    redeemer: Option<&ModelRef>,
) -> Result<Option<RedemptionFailureReason>> {
    if let Some(reason) = static_failure(coupon, price)? {
        return Ok(Some(reason));
    }
    if let Some(redeemer) = redeemer
        && coupon.is_at_maximum_usage_for(redeemer).await?
    {
        return Ok(Some(RedemptionFailureReason::AlreadyRedeemed));
    }
    Ok(None)
}

/// [`first_failure`] for the redemption itself, under the coupon's row lock: the per-redeemer cap
/// counts the redeemer's rows as they are now, never a host transaction's older snapshot.
pub(crate) async fn redemption_failure(
    coupon: &Coupon,
    price: &Money,
    redeemer: Option<&ModelRef>,
) -> Result<Option<RedemptionFailureReason>> {
    if let Some(reason) = static_failure(coupon, Some(price))? {
        return Ok(Some(reason));
    }
    if let Some(redeemer) = redeemer
        && coupon.is_at_maximum_usage_for_now(redeemer).await?
    {
        return Ok(Some(RedemptionFailureReason::AlreadyRedeemed));
    }
    Ok(None)
}

/// Every check but the per-redeemer cap (the one that reads the database).
pub(crate) fn static_failure(coupon: &Coupon, price: Option<&Money>) -> Result<Option<RedemptionFailureReason>> {
    if coupon.trashed() {
        return Ok(Some(RedemptionFailureReason::NotFound));
    }
    if let Some(price) = price {
        if !coupon.applies_to_currency(price) {
            return Ok(Some(RedemptionFailureReason::CurrencyMismatch));
        }
        if !coupon.meets_minimum_spend(price)? {
            return Ok(Some(RedemptionFailureReason::MinimumSpendNotMet));
        }
    }
    if !coupon.is_active() || coupon.is_expired() {
        return Ok(Some(RedemptionFailureReason::Expired));
    }
    if coupon.is_at_maximum_usage() {
        return Ok(Some(RedemptionFailureReason::AtMaxUsage));
    }
    Ok(None)
}

/// The error for `reason`, with the PHP twin's message.
pub(crate) fn error_for(coupon: &Coupon, reason: RedemptionFailureReason, price: &Money) -> CouponsError {
    let code = coupon.code.clone();
    match reason {
        RedemptionFailureReason::NotFound => CouponsError::NotFound { code },
        RedemptionFailureReason::CurrencyMismatch => CouponsError::CurrencyMismatch {
            code,
            expected: coupon.currency.clone().unwrap_or_default().to_uppercase(),
            actual: price.currency().code().to_owned(),
        },
        RedemptionFailureReason::MinimumSpendNotMet => match coupon.minimum_spend_money() {
            Ok(minimum) => CouponsError::MinimumSpendNotMet {
                code,
                minimum_spend: minimum.unwrap_or_else(|| zero(price)),
            },
            Err(error) => error,
        },
        RedemptionFailureReason::Expired => CouponsError::Expired { code },
        RedemptionFailureReason::AtMaxUsage => CouponsError::AtMaxUsage { code },
        RedemptionFailureReason::AlreadyRedeemed => CouponsError::AlreadyRedeemed { code },
    }
}

/// Zero in the price's currency: `price - price` never fails.
fn zero(price: &Money) -> Money {
    price.subtract(price).unwrap_or_else(|_| price.clone())
}
