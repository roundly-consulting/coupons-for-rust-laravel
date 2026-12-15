//! The package's API as a contract, so a test can swap in [`CouponsFake`](crate::CouponsFake).

use laravel::db::Builder;
use money_for_rust_laravel::{Currency, Money};
use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::codes;
use crate::data::{CouponRef, CreateCoupon, RedemptionResult};
use crate::enums::{DiscountType, RedemptionFailureReason};
use crate::error::{CouponsError, Result};
use crate::models::Coupon;

/// Everything the package offers an application (the PHP `Coupons` facade). The coupon model,
/// the [`code`](crate::CouponCode) handle and the [`HasCoupons`](crate::HasCoupons) trait all
/// go through it, so a fake sees every call.
#[async_trait]
pub trait CouponsApi: Send + Sync {
    /// Creates a coupon and fires `CouponCreated`.
    ///
    /// # Errors
    ///
    /// As [`CreateCoupon`](crate::actions::CreateCoupon::execute).
    async fn create(&self, data: CreateCoupon) -> Result<Coupon>;

    /// Creates a coupon without firing `CouponCreated`, for seeders and fixtures.
    ///
    /// # Errors
    ///
    /// As [`create`](Self::create).
    async fn create_quietly(&self, data: CreateCoupon) -> Result<Coupon>;

    /// The live coupon holding `code`, matched case-insensitively with surrounding whitespace
    /// ignored.
    ///
    /// # Errors
    ///
    /// A database error.
    async fn find(&self, code: &str) -> Result<Option<Coupon>>;

    /// Whether a live coupon holds `code`.
    ///
    /// # Errors
    ///
    /// A database error.
    async fn exists(&self, code: &str) -> Result<bool>;

    /// The coupons redeemable right now, as a query to refine.
    fn redeemable(&self) -> Builder<Coupon>;

    /// Why the coupon would be refused right now (the first failing reason in redemption
    /// order), or `None` when it is redeemable. An unknown code reports `NotFound`. Pass a price
    /// to check the currency lock and minimum spend too, and a redeemer for the per-redeemer cap.
    ///
    /// # Errors
    ///
    /// A database error, an unreadable money column, or [`CouponsError::UnsupportedKey`] for a
    /// redeemer key that doesn't fit the build while redeemers are tracked (redemption refuses it
    /// too); a refusal is never an error here.
    async fn check(
        &self,
        coupon: CouponRef,
        price: Option<Money>,
        redeemer: Option<ModelRef>,
    ) -> Result<Option<RedemptionFailureReason>>;

    /// What the coupon would take off `price`, without redeeming it: zero on a currency
    /// mismatch, so it is safe to render.
    ///
    /// # Errors
    ///
    /// [`CouponsError::NotFound`] when the code holds no coupon.
    async fn preview(&self, coupon: CouponRef, price: Money) -> Result<Money>;

    /// Redeems the coupon: validates it, increments its usage atomically, records the
    /// redemption and fires `CouponRedeemed`.
    ///
    /// # Errors
    ///
    /// As [`RedeemCoupon`](crate::actions::RedeemCoupon::execute).
    async fn redeem(&self, coupon: CouponRef, price: Money, redeemer: Option<ModelRef>) -> Result<RedemptionResult>;

    /// Revokes the coupon by expiring it now (reversible: the row stays) and fires
    /// `CouponRevoked`.
    ///
    /// # Errors
    ///
    /// [`CouponsError::NotFound`] when the code holds no coupon.
    async fn revoke(&self, coupon: CouponRef) -> Result<Coupon>;

    /// Revokes every live coupon, or only the live one holding `code`; how many. Backs
    /// `coupons:expire`.
    ///
    /// # Errors
    ///
    /// A database error.
    async fn expire_all(&self, code: Option<&str>) -> Result<u64>;

    /// Deletes the coupons that expired more than `days` days ago (30 in the PHP default), soft
    /// unless `force`; how many. Backs `coupons:prune`.
    ///
    /// # Errors
    ///
    /// [`CouponsError::NegativePruneWindow`] for a negative `days`.
    async fn prune(&self, days: i64, force: bool) -> Result<u64>;

    /// Creates a coupon of `kind` with a raw `value` (minor units of `currency` for a fixed one,
    /// basis points for a percentage), generating the code when `None`.
    ///
    /// # Errors
    ///
    /// As [`create`](Self::create).
    async fn generate(
        &self,
        kind: DiscountType,
        value: i64,
        code: Option<&str>,
        max_usage: i64,
        currency: Option<Currency>,
    ) -> Result<Coupon> {
        let mut data = CreateCoupon::new(kind, value).max_usage(max_usage);
        data.code = code.map(str::to_owned);
        data.currency = currency;
        self.create(data).await
    }

    /// The live coupon holding `code`.
    ///
    /// # Errors
    ///
    /// [`CouponsError::NotFound`] when none does.
    async fn find_or_fail(&self, code: &str) -> Result<Coupon> {
        self.find(code).await?.ok_or_else(|| CouponsError::NotFound {
            code: codes::normalize(code),
        })
    }
}
