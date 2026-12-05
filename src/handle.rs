//! The facade stand-in and the one-coupon handle: `coupons()`, `coupon_code("SUMMER")`.

use laravel::container::Inject;
use money_for_rust_laravel::Money;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::contract::CouponsApi;
use crate::data::{CouponRef, RedemptionResult};
use crate::enums::RedemptionFailureReason;
use crate::error::Result;
use crate::models::Coupon;

/// The application's coupons API (the PHP `Coupons` facade): the manager, or the fake a test
/// swapped in.
///
/// # Errors
///
/// Outside a running application (never a panic), or when the provider isn't registered.
pub async fn coupons() -> Result<Inject<dyn CouponsApi>> {
    Ok(package_toolkit_for_rust_laravel::app::resolve::<dyn CouponsApi>().await?)
}

/// One coupon, by code or row (the PHP `Coupons::code('SUMMER')`).
pub fn coupon_code(coupon: impl Into<CouponRef>) -> CouponCode {
    CouponCode { coupon: coupon.into() }
}

/// One coupon, by code or row: check, preview, redeem and revoke it. Every method goes through
/// [`coupons()`], so a fake records it.
#[derive(Debug, Clone)]
pub struct CouponCode {
    coupon: CouponRef,
}

impl CouponCode {
    /// Why the coupon would be refused right now, or `None` when it is redeemable.
    ///
    /// # Errors
    ///
    /// As [`CouponsApi::check`].
    pub async fn check(
        &self,
        price: Option<Money>,
        redeemer: Option<ModelRef>,
    ) -> Result<Option<RedemptionFailureReason>> {
        coupons().await?.check(self.coupon.clone(), price, redeemer).await
    }

    /// What the coupon would take off `price`; zero on a currency mismatch.
    ///
    /// # Errors
    ///
    /// As [`CouponsApi::preview`].
    pub async fn preview(&self, price: Money) -> Result<Money> {
        coupons().await?.preview(self.coupon.clone(), price).await
    }

    /// Redeems the coupon against `price`, for `redeemer` when named.
    ///
    /// # Errors
    ///
    /// As [`CouponsApi::redeem`].
    pub async fn redeem(&self, price: Money, redeemer: Option<ModelRef>) -> Result<RedemptionResult> {
        coupons().await?.redeem(self.coupon.clone(), price, redeemer).await
    }

    /// Revokes the coupon.
    ///
    /// # Errors
    ///
    /// As [`CouponsApi::revoke`].
    pub async fn revoke(&self) -> Result<Coupon> {
        coupons().await?.revoke(self.coupon.clone()).await
    }
}
