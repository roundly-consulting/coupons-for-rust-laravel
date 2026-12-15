use money_for_rust_laravel::Money;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::data::CouponRef;
use crate::enums::RedemptionFailureReason;
use crate::error::Result;
use crate::guard;
use crate::models::Coupon;

/// Why a coupon would be refused right now, the first failing reason in redemption order, or
/// `None` when it is redeemable (the PHP `CheckCouponAction`). The pre-checkout twin of
/// [`RedeemCoupon`](crate::actions::RedeemCoupon): the same checks, but it never locks or writes.
#[derive(Debug, Clone, Copy, Default)]
pub struct CheckCoupon;

impl CheckCoupon {
    /// The action.
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    /// An unknown code reports [`RedemptionFailureReason::NotFound`]. Pass a price to check the
    /// currency lock and minimum spend too, and a redeemer to check the per-redeemer cap.
    ///
    /// # Errors
    ///
    /// A database error, an unreadable money column, or
    /// [`CouponsError::UnsupportedKey`](crate::CouponsError::UnsupportedKey) for a redeemer whose
    /// key doesn't fit the build while redeemers are tracked (as redemption refuses it).
    pub async fn execute(
        &self,
        coupon: &CouponRef,
        price: Option<&Money>,
        redeemer: Option<&ModelRef>,
    ) -> Result<Option<RedemptionFailureReason>> {
        guard::assert_redeemer(redeemer)?;
        let found;
        let coupon = match coupon {
            CouponRef::Model(coupon) => coupon.as_ref(),
            CouponRef::Code(code) => match Coupon::live().filter(Coupon::with_code(code)).first().await? {
                Some(coupon) => {
                    found = coupon;
                    &found
                }
                None => return Ok(Some(RedemptionFailureReason::NotFound)),
            },
        };
        guard::first_failure(coupon, price, redeemer).await
    }
}
