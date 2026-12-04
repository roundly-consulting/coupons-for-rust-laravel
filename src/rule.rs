//! The `Redeemable` validation rule, for `#[validate(..)]` on a `#[laravel::input]` field or
//! `Rule::custom(..)`.

use laravel::validation::{Field, RuleError, ValidationRule};
use money_for_rust_laravel::Money;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::data::CouponRef;
use crate::enums::RedemptionFailureReason;
use crate::handle::coupons;

/// The field holds the code of a coupon that can be redeemed right now. It asks
/// [`CouponsApi::check`](crate::CouponsApi::check), the checks redemption runs, and rejects with
/// the translated message of the first failing reason (`coupons::messages.<reason>`). A
/// non-string or blank value is an unknown code.
///
/// ```ignore
/// #[laravel::input(authenticated)]
/// pub struct ApplyCoupon {
///     #[validate(required, Redeemable::new().cart_total(total).redeemer(user))]
///     code: String,
/// }
/// ```
#[derive(Debug, Clone, Default)]
pub struct Redeemable {
    cart_total: Option<Money>,
    redeemer: Option<ModelRef>,
}

impl Redeemable {
    /// The rule without a cart total or redeemer: time and usage checks only.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Also checks the currency lock and minimum spend against `cart_total`.
    #[must_use]
    pub fn cart_total(mut self, cart_total: Money) -> Self {
        self.cart_total = Some(cart_total);
        self
    }

    /// Also checks the per-redeemer cap of `redeemer`.
    #[must_use]
    pub fn redeemer(mut self, redeemer: ModelRef) -> Self {
        self.redeemer = Some(redeemer);
        self
    }
}

impl ValidationRule for Redeemable {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        let code = field.value.and_then(|value| value.as_str()).unwrap_or_default();
        let reason = if code.is_empty() {
            Some(RedemptionFailureReason::NotFound)
        } else {
            coupons()
                .await
                .map_err(laravel::Error::from)?
                .check(CouponRef::from(code), self.cart_total.clone(), self.redeemer.clone())
                .await
                .map_err(laravel::Error::from)?
        };
        match reason {
            None => Ok(()),
            Some(reason) => Err(field.reject(reason.message(code))),
        }
    }
}
