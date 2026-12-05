//! The `coupon_redemptions` row and its factory.

use laravel::db::{Builder, Condition, col};
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::numeric::Decimal;
use laravel::time::Timestamp;
use money_for_rust_laravel::{InvalidMoneyValue, Money, MoneyColumns, MoneyError};
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::error::{CouponsError, Result};
use crate::keys::{self, RedeemerId};
use crate::models::Coupon;

/// One tracked redemption (`coupon_redemptions`): who redeemed which coupon, and what it took
/// off. Written only for a redemption with a redeemer while `COUPONS_TRACK_REDEEMERS` is on.
/// Soft-deletable like the PHP twin's, so [`CouponRedemption::not_trashed`] is the live filter.
#[model(table = "coupon_redemptions")]
pub struct CouponRedemption {
    /// The key.
    pub id: i64,
    /// The redeemed coupon.
    pub coupon_id: i64,
    /// The redeemer's morph type (the host's morph alias or type name, never a Rust path).
    pub redeemer_type: Option<String>,
    /// The redeemer's key: an integer, or a UUID / ULID with the `uuid-keys` / `ulid-keys` feature.
    pub redeemer_id: Option<RedeemerId>,
    /// What the redemption took off, in minor units of `currency`.
    pub amount_discounted: Decimal,
    /// The discount's currency code.
    pub currency: String,
    /// When it was recorded.
    pub created_at: Option<Timestamp>,
    /// When it last changed.
    pub updated_at: Option<Timestamp>,
    /// When it was soft-deleted.
    pub deleted_at: Option<Timestamp>,
}

impl CouponRedemption {
    /// Rows not soft-deleted.
    #[must_use]
    pub fn not_trashed() -> Condition {
        col("coupon_redemptions.deleted_at").is_null()
    }

    /// The live redemptions of `redeemer` (the PHP `HasCoupons::couponRedemptions()`).
    ///
    /// # Errors
    ///
    /// [`CouponsError::UnsupportedKey`] for a key that doesn't fit the build's key type.
    pub fn of(redeemer: &ModelRef) -> Result<Builder<Self>> {
        let id = redeemer_key(redeemer)?;
        Ok(Self::query()
            .filter(Self::redeemer_type.eq(Some(redeemer.kind.clone())))
            .filter(Self::redeemer_id.eq(Some(id)))
            .filter(Self::not_trashed()))
    }

    /// The redeemer as a `{type, id}` reference.
    #[must_use]
    pub fn redeemer(&self) -> Option<ModelRef> {
        match (&self.redeemer_type, &self.redeemer_id) {
            (Some(kind), Some(id)) => Some(ModelRef {
                kind: kind.clone(),
                id: keys::to_ref(id),
            }),
            _ => None,
        }
    }

    /// The redeemed coupon, pruned or not.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn coupon(&self) -> Result<Option<Coupon>> {
        Ok(Coupon::query().filter(Coupon::id.eq(self.coupon_id)).first().await?)
    }

    /// What it took off, as money.
    ///
    /// # Errors
    ///
    /// The stored amount or currency can't be read.
    pub fn discount(&self) -> Result<Money> {
        match MoneyColumns::read("amount_discounted", Some(&self.amount_discounted), Some(&self.currency))? {
            Some(money) => Ok(money),
            // `read` answers `None` only for a null amount, and this column is not nullable.
            None => Err(MoneyError::from(InvalidMoneyValue::Corrupt {
                key: "amount_discounted".to_owned(),
                reason: "the amount is missing".to_owned(),
            })
            .into()),
        }
    }
}

/// The redeemer's key as the redemption columns store it (`COUPONS_KEY_TYPE`).
pub(crate) fn redeemer_key(redeemer: &ModelRef) -> Result<RedeemerId> {
    keys::parse(&redeemer.id).ok_or_else(|| CouponsError::UnsupportedKey(redeemer.clone()))
}

/// Builds redemption rows like the PHP factory: a discount of 1.00–10.00 EUR. Name the coupon
/// with [`for_coupon`](Self::for_coupon) (a fresh one is not created for you).
#[factory(CouponRedemption)]
pub struct CouponRedemptionFactory;

impl CouponRedemptionFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<CouponRedemption> {
        create!(CouponRedemption {
            coupon_id: 0_i64,
            redeemer_type: None::<String>,
            redeemer_id: None::<RedeemerId>,
            amount_discounted: Decimal::from(fake.number(100_i64..=1000)),
            currency: "EUR",
        })
    }

    /// Of `coupon`.
    #[must_use]
    pub fn for_coupon(self, coupon: &Coupon) -> Self {
        let id = coupon.id;
        self.state(move |row, _| row.coupon_id(id))
    }

    /// By `redeemer`. A key that doesn't fit the build's key type is stored as no key.
    #[must_use]
    pub fn by(self, redeemer: &ModelRef) -> Self {
        let kind = redeemer.kind.clone();
        let id = keys::parse(&redeemer.id);
        self.state(move |row, _| row.redeemer_type(Some(kind.clone())).redeemer_id(id))
    }
}
