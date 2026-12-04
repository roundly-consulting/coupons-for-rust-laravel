//! The host-model trait: `impl HasCoupons for User {}` gives the model the PHP trait's methods.
//! Every write goes through [`coupons()`](crate::coupons), so a fake records it.

use laravel::db::{self, Builder, col};
use laravel::model::Model;
use money_for_rust_laravel::Money;
use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};

use crate::data::{CouponRef, RedemptionResult};
use crate::error::Result;
use crate::handle::coupons;
use crate::models::{Coupon, CouponRedemption};

/// A redeemer (typically the host's user): its redemption history, a redeem method and a
/// redeemed check (the PHP `HasCoupons`).
pub trait HasCoupons: Model<Key: Into<RefKey>> {
    /// This redeemer's tracked redemptions.
    ///
    /// # Errors
    ///
    /// [`CouponsError::UnsupportedKey`](crate::CouponsError::UnsupportedKey) for a non-integer
    /// key.
    fn coupon_redemptions(&self) -> Result<Builder<CouponRedemption>> {
        CouponRedemption::of(&ModelRef::of(self))
    }

    /// Redeems `coupon` as this redeemer against the cart total (the price the discount comes
    /// off, in the cart's own currency).
    fn redeem_coupon(
        &self,
        coupon: impl Into<CouponRef>,
        cart_total: Money,
    ) -> impl Future<Output = Result<RedemptionResult>> + Send {
        let request = (coupon.into(), ModelRef::of(self));
        async move { coupons().await?.redeem(request.0, cart_total, Some(request.1)).await }
    }

    /// Whether this redeemer has a tracked redemption of the live coupon holding `code`
    /// (matched case-insensitively); a pruned coupon that once held it doesn't count.
    fn has_redeemed(&self, code: &str) -> impl Future<Output = Result<bool>> + Send {
        let redemptions = self.coupon_redemptions();
        let coupon = Coupon::live()
            .filter(Coupon::with_code(code))
            .filter(col("coupons.id").eq(col("coupon_redemptions.coupon_id")));
        async move { Ok(redemptions?.filter(db::exists(coupon)).exists().await?) }
    }
}
