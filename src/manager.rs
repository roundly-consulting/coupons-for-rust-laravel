//! The contract's implementation: thin methods that run an action each.

use laravel::db::Builder;
use money_for_rust_laravel::Money;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use package_toolkit_for_rust_laravel::{app, async_trait};

use crate::actions::{CheckCoupon, CreateCoupon, ExpireCoupons, PruneCoupons, RedeemCoupon, RevokeCoupon};
use crate::contract::CouponsApi;
use crate::data::{self, CouponRef, RedemptionResult};
use crate::enums::RedemptionFailureReason;
use crate::error::Result;
use crate::models::Coupon;

/// The package's API (the PHP `CouponManager`), injectable on its own.
#[derive(Debug, Clone, Copy, Default)]
pub struct CouponsManager;

impl CouponsManager {
    /// The coupon `coupon` stands for: the row given, or the live one holding the code.
    pub(crate) async fn resolve(&self, coupon: CouponRef) -> Result<Coupon> {
        match coupon {
            CouponRef::Model(coupon) => Ok(*coupon),
            CouponRef::Code(code) => self.find_or_fail(&code).await,
        }
    }
}

#[async_trait]
impl CouponsApi for CouponsManager {
    async fn create(&self, data: data::CreateCoupon) -> Result<Coupon> {
        running()?;
        CreateCoupon::new().execute(data, false).await
    }

    async fn create_quietly(&self, data: data::CreateCoupon) -> Result<Coupon> {
        running()?;
        CreateCoupon::new().execute(data, true).await
    }

    async fn find(&self, code: &str) -> Result<Option<Coupon>> {
        running()?;
        Ok(Coupon::live().filter(Coupon::with_code(code)).first().await?)
    }

    async fn exists(&self, code: &str) -> Result<bool> {
        running()?;
        Ok(Coupon::live().filter(Coupon::with_code(code)).exists().await?)
    }

    fn redeemable(&self) -> Builder<Coupon> {
        Coupon::live().filter(Coupon::redeemable())
    }

    async fn check(
        &self,
        coupon: CouponRef,
        price: Option<Money>,
        redeemer: Option<ModelRef>,
    ) -> Result<Option<RedemptionFailureReason>> {
        running()?;
        CheckCoupon::new()
            .execute(&coupon, price.as_ref(), redeemer.as_ref())
            .await
    }

    async fn preview(&self, coupon: CouponRef, price: Money) -> Result<Money> {
        running()?;
        self.resolve(coupon).await?.preview_discount(&price)
    }

    async fn redeem(&self, coupon: CouponRef, price: Money, redeemer: Option<ModelRef>) -> Result<RedemptionResult> {
        running()?;
        RedeemCoupon::new()
            .execute(data::RedeemCoupon {
                coupon,
                price,
                redeemer,
            })
            .await
    }

    async fn revoke(&self, coupon: CouponRef) -> Result<Coupon> {
        running()?;
        let coupon = self.resolve(coupon).await?;
        RevokeCoupon::new().execute(coupon).await
    }

    async fn expire_all(&self, code: Option<&str>) -> Result<u64> {
        running()?;
        ExpireCoupons::new().execute(code).await
    }

    async fn prune(&self, days: i64, force: bool) -> Result<u64> {
        running()?;
        PruneCoupons::new().execute(days, force).await
    }
}

/// `Ok` inside a running application: the actions read the database, which panics outside one.
fn running() -> Result<()> {
    Ok(app::ensure_running("CouponsManager")?)
}
