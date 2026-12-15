//! The `coupons` row and its factory.

use laravel::db::{Builder, Condition, col};
use laravel::model::{Faker, IntoCreate, create, factory, model, update};
use laravel::numeric::Decimal;
use laravel::time::{Dates, Timestamp, ToSpan};
use money_for_rust_laravel::{Currency, CurrencyMismatch, Discount, Money, MoneyColumns, MoneyError, RoundingMode};
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::Value;

use crate::codes;
use crate::config::CouponsConfig;
use crate::data::{CouponRef, RedemptionResult};
use crate::enums::DiscountType;
use crate::error::{CouponsError, Result};
use crate::handle::coupons as api;
use crate::models::CouponRedemption;
use crate::models::coupon_redemption::redeemer_key;

/// One coupon (`coupons`): a fixed amount, a percentage or free shipping, with optional global
/// and per-redeemer usage caps, a currency lock, a minimum spend, a cap on the discount and an
/// activation window.
///
/// Every package write and lookup stores and matches the code in its canonical form
/// ([`codes::normalize`]). Pruned coupons are soft-deleted, like the PHP twin's:
/// `Coupon::query()` sees every row, [`Coupon::not_trashed`] is the live-rows filter every
/// package read applies. The money columns are raw columns here; read them through
/// [`locked_currency`](Self::locked_currency), [`minimum_spend_money`](Self::minimum_spend_money)
/// and [`max_discount_money`](Self::max_discount_money). The generated `undeleted_code` column,
/// which keeps live codes unique, is never read or written by the model.
#[model(table = "coupons", route_key = "code")]
pub struct Coupon {
    /// The key.
    pub id: i64,
    /// How the value applies (the `type` column).
    #[default]
    #[column("type")]
    #[serde(rename = "type")]
    pub kind: DiscountType,
    /// Fixed: minor units of `currency`; percentage: basis points (2500 = 25 %); free shipping: 0.
    pub value: i64,
    /// The code, trimmed and upper-cased.
    pub code: String,
    /// How many times it was redeemed.
    #[default]
    pub usage: i64,
    /// The global cap; `0` is unlimited.
    #[default]
    pub max_usage: i64,
    /// The per-redeemer cap; `0` is unlimited.
    #[default]
    pub max_usage_per_redeemer: i64,
    /// The currency it is locked to (shared by the minimum spend and the cap), if any.
    pub currency: Option<String>,
    /// The minimum spend, in minor units of `currency`.
    pub minimum_spend: Option<Decimal>,
    /// The most a redemption may take off, in minor units of `currency`.
    pub max_discount: Option<Decimal>,
    /// When it became redeemable; never-activated coupons are refused.
    pub activated_at: Option<Timestamp>,
    /// When it expires (or was revoked).
    pub expires_at: Option<Timestamp>,
    /// Free-form data.
    pub meta: Option<Value>,
    /// When it was created.
    pub created_at: Option<Timestamp>,
    /// When it last changed.
    pub updated_at: Option<Timestamp>,
    /// When it was pruned (soft-deleted).
    pub deleted_at: Option<Timestamp>,
}

fn now() -> Timestamp {
    laravel::now().timestamp()
}

impl Coupon {
    /// An unsaved coupon (key `0`) holding `code` as given, unlocked, uncapped and never
    /// activated: for previews, the fake and tests. Nothing is written.
    #[must_use]
    pub fn unsaved(code: impl Into<String>, kind: DiscountType, value: i64) -> Self {
        Self {
            id: 0,
            kind,
            value,
            code: code.into(),
            usage: 0,
            max_usage: 0,
            max_usage_per_redeemer: 0,
            currency: None,
            minimum_spend: None,
            max_discount: None,
            activated_at: None,
            expires_at: None,
            meta: None,
            created_at: None,
            updated_at: None,
            deleted_at: None,
            __connection: laravel::model::__Connection::default(),
        }
    }

    /// Rows not pruned: `deleted_at IS NULL` (the PHP `SoftDeletes` scope).
    #[must_use]
    pub fn not_trashed() -> Condition {
        col("coupons.deleted_at").is_null()
    }

    /// The pruned rows only (the PHP `onlyTrashed()`).
    #[must_use]
    pub fn only_trashed() -> Condition {
        col("coupons.deleted_at").is_not_null()
    }

    /// The live coupons: `Coupon::query()` without the pruned ones.
    pub fn live() -> Builder<Self> {
        Self::query().filter(Self::not_trashed())
    }

    /// Coupons whose activation window has started (the PHP `active` scope).
    #[must_use]
    pub fn active() -> Condition {
        Self::activated_at.is_not_null() & Self::activated_at.le(Some(now()))
    }

    /// Coupons past their expiry (the PHP `expired` scope).
    #[must_use]
    pub fn expired() -> Condition {
        Self::expires_at.is_not_null() & Self::expires_at.le(Some(now()))
    }

    /// Coupons that reached a positive global cap (the PHP `exhausted` scope).
    #[must_use]
    pub fn exhausted() -> Condition {
        Self::max_usage.gt(0_i64) & col("coupons.usage").ge(col("coupons.max_usage"))
    }

    /// Coupons redeemable right now: active, not expired, not exhausted (the PHP `redeemable`
    /// scope). Combine with [`not_trashed`](Self::not_trashed).
    #[must_use]
    pub fn redeemable() -> Condition {
        let now = now();
        Self::activated_at.is_not_null()
            & Self::activated_at.le(Some(now))
            & (Self::expires_at.is_null() | Self::expires_at.gt(Some(now)))
            & (Self::max_usage.le(0_i64) | col("coupons.usage").lt(col("coupons.max_usage")))
    }

    /// The coupon holding `code`, matched in its canonical form (the PHP `whereCode` scope). A
    /// blank code matches nothing.
    #[must_use]
    pub fn with_code(code: &str) -> Condition {
        let code = codes::normalize(code);
        if code.is_empty() {
            return laravel::db::any(Vec::<Condition>::new());
        }
        col("coupons.code").eq(code)
    }

    /// Whether it was pruned.
    #[must_use]
    pub fn trashed(&self) -> bool {
        self.deleted_at.is_some()
    }

    /// Whether it is stored (an in-memory coupon of [`CouponsFake`](crate::CouponsFake) is not).
    #[must_use]
    pub fn exists(&self) -> bool {
        self.id != 0
    }

    /// The currency it is locked to, if any.
    ///
    /// # Errors
    ///
    /// The stored code isn't a registered currency.
    pub fn locked_currency(&self) -> Result<Option<Currency>> {
        match self.currency_code() {
            Some(code) => Ok(Some(Currency::of(code)?)),
            None => Ok(None),
        }
    }

    fn currency_code(&self) -> Option<&str> {
        self.currency.as_deref().filter(|code| !code.trim().is_empty())
    }

    /// The minimum spend, if any.
    ///
    /// # Errors
    ///
    /// The stored amount or currency can't be read.
    pub fn minimum_spend_money(&self) -> Result<Option<Money>> {
        Ok(MoneyColumns::read(
            "minimum_spend",
            self.minimum_spend.as_ref(),
            self.currency_code(),
        )?)
    }

    /// The cap on the discount, if any.
    ///
    /// # Errors
    ///
    /// The stored amount or currency can't be read.
    pub fn max_discount_money(&self) -> Result<Option<Money>> {
        Ok(MoneyColumns::read(
            "max_discount",
            self.max_discount.as_ref(),
            self.currency_code(),
        )?)
    }

    /// Activated, not expired and below its global cap.
    #[must_use]
    pub fn can_be_applied(&self) -> bool {
        !self.is_at_maximum_usage() && self.is_active() && !self.is_expired()
    }

    /// A positive global cap is set and reached; `0` is unlimited.
    #[must_use]
    pub fn is_at_maximum_usage(&self) -> bool {
        self.max_usage > 0 && self.usage >= self.max_usage
    }

    /// Redeemed at least once.
    #[must_use]
    pub fn has_been_used_at_least_once(&self) -> bool {
        self.usage > 0
    }

    /// Expired at or before now (a coupon revoked this very instant is expired).
    #[must_use]
    pub fn is_expired(&self) -> bool {
        self.expires_at.is_some_and(|at| at <= now())
    }

    /// Activated at or before now.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.activated_at.is_some_and(|at| at <= now())
    }

    /// A free-shipping coupon.
    #[must_use]
    pub fn is_free_shipping(&self) -> bool {
        self.kind == DiscountType::FreeShipping
    }

    /// Whether the host should zero its own shipping total for this coupon.
    #[must_use]
    pub fn applies_to_shipping(&self) -> bool {
        self.is_free_shipping()
    }

    /// An unlocked coupon applies to any currency; a locked one to its own.
    #[must_use]
    pub fn applies_to_currency(&self, price: &Money) -> bool {
        self.currency_code()
            .is_none_or(|code| code.eq_ignore_ascii_case(price.currency().code()))
    }

    /// No minimum spend, or `price` meets it. Check [`applies_to_currency`](Self::applies_to_currency)
    /// first: the minimum spend shares the currency lock.
    ///
    /// # Errors
    ///
    /// `price` is in another currency than the minimum spend.
    pub fn meets_minimum_spend(&self, price: &Money) -> Result<bool> {
        match self.minimum_spend_money()? {
            Some(minimum) => Ok(price.is_greater_than_or_equal_to(&minimum)?),
            None => Ok(true),
        }
    }

    /// The coupon as a money [`Discount`] for a basket in `currency` (the coupon's own currency
    /// wins when it is locked), labelled with the code. Hosts compose it with other discounts in
    /// a money `DiscountStack`; a free-shipping discount targets the shipping.
    ///
    /// # Errors
    ///
    /// [`CouponsError::FixedWithoutCurrency`] for a fixed coupon with no currency (a row written
    /// around the package), or an unreadable money column.
    pub fn discount(&self, currency: &Currency) -> Result<Discount> {
        let locked = self.locked_currency()?;
        if self.kind == DiscountType::Fixed && locked.is_none() {
            return Err(CouponsError::FixedWithoutCurrency {
                code: self.code.clone(),
            });
        }
        let currency = locked.unwrap_or_else(|| currency.clone());
        let discount = self
            .kind
            .to_discount(self.value, &currency, self.max_discount_money()?.as_ref())?;
        Ok(if self.code.is_empty() {
            discount
        } else {
            discount.labelled(self.code.clone())
        })
    }

    /// What the coupon takes off `price`: between zero and the price, never above the cap.
    /// Percentages round half away from zero. Free shipping takes nothing off the goods.
    ///
    /// # Errors
    ///
    /// A money `CurrencyMismatch` when the coupon is locked to another currency, and
    /// [`CouponsError::FixedWithoutCurrency`].
    pub fn discount_for(&self, price: &Money) -> Result<Money> {
        if let Some(locked) = self.locked_currency()?
            && &locked != price.currency()
        {
            return Err(MoneyError::from(CurrencyMismatch::Between {
                code: locked.code().to_owned(),
                exponent: locked.exponent(),
                other_code: price.currency().code().to_owned(),
                other_exponent: price.currency().exponent(),
            })
            .into());
        }
        if self.is_free_shipping() {
            return Ok(Money::zero(price.currency())?);
        }
        Ok(self
            .discount(price.currency())?
            .amount_for(price, RoundingMode::HalfAwayFromZero)?)
    }

    /// `price` minus the discount; never negative.
    ///
    /// # Errors
    ///
    /// As [`discount_for`](Self::discount_for).
    pub fn apply(&self, price: &Money) -> Result<Money> {
        Ok(price.subtract(&self.discount_for(price)?)?)
    }

    /// The display-safe [`discount_for`](Self::discount_for): zero on a currency mismatch.
    ///
    /// # Errors
    ///
    /// An unreadable money column or a fixed coupon without a currency.
    pub fn preview_discount(&self, price: &Money) -> Result<Money> {
        if !self.applies_to_currency(price) {
            return Ok(Money::zero(price.currency())?);
        }
        self.discount_for(price)
    }

    /// Redemptions left before the global cap; `None` when it is unlimited.
    #[must_use]
    pub fn remaining_usage(&self) -> Option<i64> {
        (self.max_usage > 0).then(|| (self.max_usage - self.usage).max(0))
    }

    /// The share of the global cap used (0–100, two decimals, half away from zero); `None` when
    /// it is unlimited.
    #[must_use]
    pub fn usage_percentage(&self) -> Option<f64> {
        if self.max_usage <= 0 {
            return None;
        }
        // Exact: hundredths of a percent from integers, rounded once (PHP's float division and
        // `round()` agree on every integer pair a cap can hold, pinned by the golden).
        let numerator = i128::from(self.usage) * 10_000;
        let denominator = i128::from(self.max_usage);
        let rounded = if numerator >= 0 {
            (2 * numerator + denominator) / (2 * denominator)
        } else {
            -((-2 * numerator + denominator) / (2 * denominator))
        };
        let hundredths = u16::try_from(rounded.clamp(0, 10_000)).unwrap_or(0);
        Some(f64::from(hundredths) / 100.0)
    }

    /// The live redemptions of this coupon.
    pub fn redemptions(&self) -> Builder<CouponRedemption> {
        CouponRedemption::query()
            .filter(CouponRedemption::coupon_id.eq(self.id))
            .filter(CouponRedemption::not_trashed())
    }

    /// How many times `redeemer` redeemed this coupon (tracked redemptions).
    ///
    /// # Errors
    ///
    /// [`CouponsError::UnsupportedKey`] for a non-integer key, or a database error.
    pub async fn usage_by(&self, redeemer: &ModelRef) -> Result<i64> {
        let id = redeemer_key(redeemer)?;
        let count = self
            .redemptions()
            .filter(CouponRedemption::redeemer_type.eq(Some(redeemer.kind.clone())))
            .filter(CouponRedemption::redeemer_id.eq(Some(id)))
            .count()
            .await?;
        Ok(i64::try_from(count).unwrap_or(i64::MAX))
    }

    /// Whether `redeemer` reached the per-redeemer cap; `0` is unlimited. Never enforced while
    /// `COUPONS_TRACK_REDEEMERS` is off: no rows are written then.
    ///
    /// # Errors
    ///
    /// As [`usage_by`](Self::usage_by).
    pub async fn is_at_maximum_usage_for(&self, redeemer: &ModelRef) -> Result<bool> {
        Ok(self.max_usage_per_redeemer > 0
            && CouponsConfig::current()?.track_redeemers
            && self.usage_by(redeemer).await? >= self.max_usage_per_redeemer)
    }

    /// [`is_at_maximum_usage_for`](Self::is_at_maximum_usage_for) for the redemption, under the
    /// coupon's row lock: the redeemer's rows are read with a shared lock, so they are the rows
    /// as they are now. A plain read inside a host's MySQL transaction (REPEATABLE READ) sees the
    /// snapshot of its first read and misses a redemption committed since. PostgreSQL refuses a
    /// lock with an aggregate, so the keys are read (no more than the cap) and counted here.
    pub(crate) async fn is_at_maximum_usage_for_now(&self, redeemer: &ModelRef) -> Result<bool> {
        let Ok(cap) = u64::try_from(self.max_usage_per_redeemer) else {
            return Ok(false);
        };
        if cap == 0 || !CouponsConfig::current()?.track_redeemers {
            return Ok(false);
        }
        let id = redeemer_key(redeemer)?;
        let rows: Vec<i64> = self
            .redemptions()
            .filter(CouponRedemption::redeemer_type.eq(Some(redeemer.kind.clone())))
            .filter(CouponRedemption::redeemer_id.eq(Some(id)))
            .shared_lock()
            .limit(cap)
            .pluck(CouponRedemption::id)
            .await?;
        Ok(rows.len() as u64 >= cap)
    }

    /// Redemptions `redeemer` has left; `None` when tracking is off or the cap is unlimited.
    ///
    /// # Errors
    ///
    /// As [`usage_by`](Self::usage_by).
    pub async fn remaining_usage_for(&self, redeemer: &ModelRef) -> Result<Option<i64>> {
        if !CouponsConfig::current()?.track_redeemers || self.max_usage_per_redeemer <= 0 {
            return Ok(None);
        }
        Ok(Some(
            (self.max_usage_per_redeemer - self.usage_by(redeemer).await?).max(0),
        ))
    }

    /// Whether `redeemer` could redeem it right now (the checks redemption runs; pass a price to
    /// check the currency and minimum spend too). Goes through [`coupons()`](crate::coupons).
    ///
    /// # Errors
    ///
    /// A database error, or [`CouponsError::UnsupportedKey`] for a redeemer key that doesn't fit
    /// the build while redeemers are tracked.
    pub async fn is_redeemable_by(&self, redeemer: Option<&ModelRef>, price: Option<&Money>) -> Result<bool> {
        Ok(api()
            .await?
            .check(CouponRef::from(self), price.cloned(), redeemer.cloned())
            .await?
            .is_none())
    }

    /// Redeems it for `redeemer` against `price` through [`coupons()`](crate::coupons), so a
    /// fake records it.
    ///
    /// # Errors
    ///
    /// As [`CouponsApi::redeem`](crate::CouponsApi::redeem).
    pub async fn redeem_by(&self, redeemer: Option<ModelRef>, price: Money) -> Result<RedemptionResult> {
        api().await?.redeem(CouponRef::from(self), price, redeemer).await
    }

    /// Activates it at `at` (now when `None`) and saves.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn activate(&mut self, at: Option<Timestamp>) -> Result<()> {
        update!(self {
            activated_at: Some(at.unwrap_or_else(now))
        })
        .await?;
        Ok(())
    }

    /// Expires it at `at` (now when `None`) and saves. [`CouponsApi::revoke`](crate::CouponsApi::revoke)
    /// does the same and tells listeners.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn expire(&mut self, at: Option<Timestamp>) -> Result<()> {
        update!(self {
            expires_at: Some(at.unwrap_or_else(now))
        })
        .await?;
        Ok(())
    }

    /// Sets the global cap and saves.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn set_max_usage_to(&mut self, max_usage: i64) -> Result<()> {
        update!(self { max_usage: max_usage }).await?;
        Ok(())
    }

    /// Soft-deletes it: the row and its redemption history stay, and its code is free again.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn trash(&mut self) -> Result<()> {
        update!(self {
            deleted_at: Some(now())
        })
        .await?;
        Ok(())
    }

    /// Restores a soft-deleted coupon.
    ///
    /// # Errors
    ///
    /// A database error, or a unique violation when a live coupon took its code meanwhile.
    pub async fn restore(&mut self) -> Result<()> {
        update!(self {
            deleted_at: None::<Timestamp>
        })
        .await?;
        Ok(())
    }

    /// Deletes it for good, with its redemptions (the foreign key cascades).
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn force_delete(self) -> Result<()> {
        self.delete().await?;
        Ok(())
    }
}

/// Builds coupon rows like the PHP factory: a random type, value and unique code, unlocked
/// unless fixed (fixed coupons are locked to `COUPONS_CURRENCY`), inactive until
/// [`active`](Self::active).
#[factory(Coupon)]
pub struct CouponFactory;

/// A six-character code from a unique number: letter, letter, digit, digit, letter, letter
/// (the PHP `bothify('??##??')`).
fn bothify(mut number: u64) -> String {
    let mut code = String::with_capacity(6);
    for radix in [26_u64, 26, 10, 10, 26, 26] {
        let digit = u8::try_from(number % radix).unwrap_or(0);
        number /= radix;
        code.push(char::from(if radix == 26 { b'A' + digit } else { b'0' + digit }));
    }
    code
}

/// `COUPONS_CURRENCY` for a factory state; `USD`, its default, outside an application.
fn default_currency() -> String {
    CouponsConfig::current().map_or_else(|_| "USD".to_owned(), |config| config.default_currency())
}

fn minor(money: &Money) -> Decimal {
    MoneyColumns::write("coupons", money).map_or_else(|_| Decimal::from(0), |(amount, _)| amount)
}

impl CouponFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Coupon> {
        let kind = *fake.pick(&DiscountType::ALL);
        let value = match kind {
            DiscountType::Fixed => fake.number(100_i64..=1000),
            DiscountType::Percentage => fake.number(100_i64..=5000),
            DiscountType::FreeShipping => 0,
        };
        let code = bothify(fake.unique().number(0_u64..45_697_600));
        let currency = (kind == DiscountType::Fixed).then(default_currency);
        create!(Coupon {
            code: code,
            kind: kind,
            value: value,
            currency: currency,
            usage: 0_i64,
            max_usage: 0_i64,
        })
    }

    /// Activated an hour ago.
    #[must_use]
    pub fn active(self) -> Self {
        self.state(|coupon, _| coupon.activated_at(Some(laravel::now().minus(1.hours()).timestamp())))
    }

    /// Expired an hour ago.
    #[must_use]
    pub fn expired(self) -> Self {
        self.state(|coupon, _| coupon.expires_at(Some(laravel::now().minus(1.hours()).timestamp())))
    }

    /// A fixed coupon of `value` minor units, locked to `currency` (`COUPONS_CURRENCY` when
    /// `None`).
    #[must_use]
    pub fn fixed(self, value: i64, currency: Option<&str>) -> Self {
        let currency = currency.map(str::to_uppercase);
        self.state(move |coupon, _| {
            coupon
                .kind(DiscountType::Fixed)
                .value(value)
                .currency(Some(currency.clone().unwrap_or_else(default_currency)))
        })
    }

    /// A percentage coupon of `basis_points` (1000 = 10 %), unlocked.
    #[must_use]
    pub fn percentage(self, basis_points: i64) -> Self {
        self.state(move |coupon, _| {
            coupon
                .kind(DiscountType::Percentage)
                .value(basis_points)
                .currency(None::<String>)
        })
    }

    /// A free-shipping coupon, unlocked.
    #[must_use]
    pub fn free_shipping(self) -> Self {
        self.state(|coupon, _| {
            coupon
                .kind(DiscountType::FreeShipping)
                .value(0_i64)
                .currency(None::<String>)
        })
    }

    /// A percentage coupon of `basis_points` capped at `max_discount` (5.00 in
    /// `COUPONS_CURRENCY` when `None`), locked to the cap's currency.
    #[must_use]
    pub fn capped_percentage(self, basis_points: i64, max_discount: Option<Money>) -> Self {
        self.state(move |coupon, _| {
            let cap = max_discount
                .clone()
                .map_or_else(|| Money::of_minor(500_i64, default_currency().as_str()), Ok);
            let Ok(cap) = cap else {
                return coupon.kind(DiscountType::Percentage).value(basis_points);
            };
            coupon
                .kind(DiscountType::Percentage)
                .value(basis_points)
                .currency(Some(cap.currency().code().to_owned()))
                .max_discount(Some(minor(&cap)))
        })
    }

    /// A minimum spend, locking the coupon to its currency.
    #[must_use]
    pub fn with_minimum_spend(self, minimum_spend: Money) -> Self {
        self.state(move |coupon, _| {
            coupon
                .currency(Some(minimum_spend.currency().code().to_owned()))
                .minimum_spend(Some(minor(&minimum_spend)))
        })
    }

    /// Locked to `currency`.
    #[must_use]
    pub fn for_currency(self, currency: &str) -> Self {
        let currency = currency.to_uppercase();
        self.state(move |coupon, _| coupon.currency(Some(currency.clone())))
    }

    /// Holding `code` (normalised).
    #[must_use]
    pub fn code(self, code: &str) -> Self {
        let code = codes::normalize(code);
        self.state(move |coupon, _| coupon.code(code.clone()))
    }

    /// With a global cap.
    #[must_use]
    pub fn max_usage(self, max_usage: i64) -> Self {
        self.state(move |coupon, _| coupon.max_usage(max_usage))
    }

    /// With a per-redeemer cap.
    #[must_use]
    pub fn max_usage_per_redeemer(self, max_usage: i64) -> Self {
        self.state(move |coupon, _| coupon.max_usage_per_redeemer(max_usage))
    }

    /// Already redeemed `usage` times.
    #[must_use]
    pub fn usage(self, usage: i64) -> Self {
        self.state(move |coupon, _| coupon.usage(usage))
    }
}
