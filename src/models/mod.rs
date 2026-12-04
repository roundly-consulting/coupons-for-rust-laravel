//! The package's tables.

mod coupon;
pub(crate) mod coupon_redemption;

pub use coupon::{Coupon, CouponFactory};
pub use coupon_redemption::{CouponRedemption, CouponRedemptionFactory};
