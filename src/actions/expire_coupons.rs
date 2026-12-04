use laravel::stream::TryStreamExt;

use crate::actions::RevokeCoupon;
use crate::error::Result;
use crate::models::Coupon;

/// The admin kill-switch: revokes every live coupon with no expiry yet or one still ahead,
/// through [`RevokeCoupon`], so `CouponRevoked` fires once per coupon (the PHP
/// `ExpireCouponsAction`).
#[derive(Debug, Clone, Copy, Default)]
pub struct ExpireCoupons {
    revoke: RevokeCoupon,
}

impl ExpireCoupons {
    /// The action.
    #[must_use]
    pub fn new() -> Self {
        Self { revoke: RevokeCoupon }
    }

    /// Returns how many coupons were revoked. `code` narrows the sweep to the live coupon
    /// holding it (zero when there is none). Pages by key, so revoking under the filter is safe.
    ///
    /// # Errors
    ///
    /// A database error; the coupons revoked before it stay revoked.
    pub async fn execute(&self, code: Option<&str>) -> Result<u64> {
        let now = laravel::now().timestamp();
        let mut query = Coupon::live().filter(Coupon::expires_at.is_null() | Coupon::expires_at.gt(Some(now)));
        if let Some(code) = code {
            query = query.filter(Coupon::with_code(code));
        }
        let mut count = 0;
        let mut pages = query.chunk_by_id(100);
        while let Some(coupons) = pages.try_next().await? {
            for coupon in coupons {
                self.revoke.execute(coupon).await?;
                count += 1;
            }
        }
        Ok(count)
    }
}
