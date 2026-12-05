use laravel::model::{create, update};
use money_for_rust_laravel::{Money, MoneyColumns};
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::actions::transaction;
use crate::codes;
use crate::config::CouponsConfig;
use crate::data::{CouponRef, RedeemCoupon as Input, RedemptionResult};
use crate::enums::RedemptionFailureReason;
use crate::error::{CouponsError, Result};
use crate::events::{CouponExhausted, CouponRedeemed, CouponRedemptionFailed};
use crate::guard;
use crate::models::coupon_redemption::redeemer_key;
use crate::models::{Coupon, CouponRedemption};

/// Validates and redeems a coupon atomically (the PHP `RedeemCouponAction`): the checks and the
/// usage increment run in one transaction against the coupon row locked for update, so two
/// concurrent redemptions can never pass a cap together.
#[derive(Debug, Clone, Copy, Default)]
pub struct RedeemCoupon;

impl RedeemCoupon {
    /// The action.
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    /// Redeems the coupon against the price, for the redeemer when one is named: increments the
    /// usage (`usage = usage + 1`), records a redemption row while redeemers are tracked, and
    /// fires [`CouponRedeemed`] (and [`CouponExhausted`] on the last use) after the commit. A
    /// refusal fires [`CouponRedemptionFailed`] at once and returns the matching error.
    ///
    /// # Errors
    ///
    /// [`CouponsError::NotFound`], one of the not-redeemable errors
    /// ([`CouponsError::is_not_redeemable`]), [`CouponsError::UnsupportedKey`] for a tracked
    /// redeemer with a non-integer key, or a database error.
    pub async fn execute(&self, input: Input) -> Result<RedemptionResult> {
        let Input {
            coupon,
            price,
            redeemer,
        } = input;
        let track = CouponsConfig::current()?.track_redeemers;
        if track && let Some(redeemer) = &redeemer {
            redeemer_key(redeemer)?;
        }
        let id = resolve_id(&coupon, redeemer.as_ref()).await?;
        let describe = coupon.describe().to_owned();
        transaction(async move || {
            let Some(mut coupon) = Coupon::live()
                .filter(Coupon::id.eq(id))
                .lock_for_update()
                .first()
                .await?
            else {
                fail(describe.clone(), RedemptionFailureReason::NotFound, redeemer.clone()).await?;
                return Err(CouponsError::NotFound { code: describe });
            };
            if let Some(reason) = guard::first_failure(&coupon, Some(&price), redeemer.as_ref()).await? {
                fail(coupon.code.clone(), reason, redeemer.clone()).await?;
                return Err(guard::error_for(&coupon, reason, &price));
            }
            let discount = coupon.discount_for(&price)?;
            let total = price.subtract(&discount)?;
            update!(coupon { usage += 1 }).await?;
            coupon.refresh().await?;
            if track && let Some(redeemer) = &redeemer {
                record(&coupon, &discount, redeemer).await?;
            }
            let result = RedemptionResult {
                free_shipping: coupon.is_free_shipping(),
                coupon: coupon.clone(),
                discount,
                total,
                redeemer: redeemer.clone(),
            };
            CouponRedeemed {
                coupon: coupon.clone(),
                result: result.clone(),
            }
            .dispatch()
            .await?;
            // Exactly once: only the redemption that brings usage up to the cap matches; the
            // next attempt is refused before it can increment.
            if coupon.max_usage > 0 && coupon.usage == coupon.max_usage {
                CouponExhausted { coupon }.dispatch().await?;
            }
            Ok(result)
        })
        .await
    }
}

/// The key of the coupon to lock: a row's own, or the live coupon holding the code.
async fn resolve_id(coupon: &CouponRef, redeemer: Option<&ModelRef>) -> Result<i64> {
    match coupon {
        CouponRef::Model(coupon) => Ok(coupon.id),
        CouponRef::Code(code) => {
            if let Some(coupon) = Coupon::live().filter(Coupon::with_code(code)).first().await? {
                return Ok(coupon.id);
            }
            let code = codes::normalize(code);
            fail(code.clone(), RedemptionFailureReason::NotFound, redeemer.cloned()).await?;
            Err(CouponsError::NotFound { code })
        }
    }
}

async fn fail(code: String, reason: RedemptionFailureReason, redeemer: Option<ModelRef>) -> Result<()> {
    CouponRedemptionFailed { code, reason, redeemer }.dispatch().await?;
    Ok(())
}

async fn record(coupon: &Coupon, discount: &Money, redeemer: &ModelRef) -> Result<()> {
    let (amount, currency) = MoneyColumns::write("amount_discounted", discount)?;
    create!(CouponRedemption {
        coupon_id: coupon.id,
        redeemer_type: Some(redeemer.kind.clone()),
        redeemer_id: Some(redeemer_key(redeemer)?),
        amount_discounted: amount,
        currency: currency,
    })
    .await?;
    Ok(())
}
