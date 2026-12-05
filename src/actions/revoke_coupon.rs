use crate::error::Result;
use crate::events::CouponRevoked;
use crate::models::Coupon;

/// Revokes a coupon: expires it now and fires [`CouponRevoked`] (the PHP
/// `RevokeCouponAction`). The one path `revoke()` and `expire_all()` (`coupons:expire`) both
/// take, so listeners hear about every revocation. Reversible: the row stays.
#[derive(Debug, Clone, Copy, Default)]
pub struct RevokeCoupon;

impl RevokeCoupon {
    /// The action.
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    /// Revokes `coupon` and returns it as saved. A failing `CouponRevoked` listener is reported:
    /// the revocation is stored.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn execute(&self, mut coupon: Coupon) -> Result<Coupon> {
        coupon.expire(None).await?;
        crate::actions::after_write(CouponRevoked { coupon: coupon.clone() }.dispatch()).await;
        Ok(coupon)
    }
}
