//! The package's input and output structs (the PHP DTOs).

use money_for_rust_laravel::{Currency, Money, Percentage};
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::enums::DiscountType;
use crate::error::{CouponsError, Result};
use crate::models::Coupon;

/// A coupon by code or as a loaded row (the PHP `Coupon|string`). A code is matched in its
/// canonical form; a row is used as given (its key, for a redemption).
#[derive(Debug, Clone)]
pub enum CouponRef {
    /// A code, matched case-insensitively with surrounding whitespace ignored.
    Code(String),
    /// A loaded coupon.
    Model(Box<Coupon>),
}

impl CouponRef {
    /// The code as given (a row's stored code), for messages and events.
    #[must_use]
    pub fn describe(&self) -> &str {
        match self {
            Self::Code(code) => code,
            Self::Model(coupon) => &coupon.code,
        }
    }
}

impl From<&str> for CouponRef {
    fn from(code: &str) -> Self {
        Self::Code(code.to_owned())
    }
}

impl From<String> for CouponRef {
    fn from(code: String) -> Self {
        Self::Code(code)
    }
}

impl From<&String> for CouponRef {
    fn from(code: &String) -> Self {
        Self::Code(code.clone())
    }
}

impl From<Coupon> for CouponRef {
    fn from(coupon: Coupon) -> Self {
        Self::Model(Box::new(coupon))
    }
}

impl From<&Coupon> for CouponRef {
    fn from(coupon: &Coupon) -> Self {
        Self::Model(Box::new(coupon.clone()))
    }
}

/// What to create (the PHP `CreateCouponData`). Start from [`fixed`](Self::fixed),
/// [`percentage`](Self::percentage) or [`free_shipping`](Self::free_shipping), then chain the
/// optional parts.
///
/// ```
/// use coupons_for_rust_laravel::data::CreateCoupon;
/// use money_for_rust_laravel::{Money, Percentage};
///
/// let summer = CreateCoupon::percentage(&Percentage::of(25)?)?
///     .code("SUMMER")
///     .max_usage(100)
///     .max_discount(Money::of_minor(1000, "EUR")?);
/// assert_eq!(summer.value, 2500);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct CreateCoupon {
    /// How the value applies.
    pub kind: DiscountType,
    /// Fixed: minor units of `currency`; percentage: basis points (2500 = 25 %); free shipping: 0.
    pub value: i64,
    /// The currency lock: required for a fixed coupon, implied by a minimum spend or cap.
    pub currency: Option<Currency>,
    /// The code; `None` generates one in the configured format.
    pub code: Option<String>,
    /// The global cap; `0` is unlimited.
    pub max_usage: i64,
    /// The minimum spend.
    pub minimum_spend: Option<Money>,
    /// The cap on what a redemption takes off.
    pub max_discount: Option<Money>,
}

impl CreateCoupon {
    /// A coupon of `kind` and raw `value` (minor units or basis points), nothing else set.
    #[must_use]
    pub fn new(kind: DiscountType, value: i64) -> Self {
        Self {
            kind,
            value,
            currency: None,
            code: None,
            max_usage: 0,
            minimum_spend: None,
            max_discount: None,
        }
    }

    /// A fixed amount off, locked to the amount's currency.
    ///
    /// # Errors
    ///
    /// The amount doesn't fit 64-bit minor units (the `value` column is a bigint).
    pub fn fixed(amount: &Money) -> Result<Self> {
        Ok(Self::new(DiscountType::Fixed, amount.minor_i64()?).currency(amount.currency().clone()))
    }

    /// A percentage off (`Percentage::of(25)?`, `Percentage::of("12.5")?`).
    ///
    /// # Errors
    ///
    /// The percentage has more than two fraction digits (it is stored in basis points).
    pub fn percentage(percent: &Percentage) -> Result<Self> {
        Ok(Self::new(DiscountType::Percentage, percent.basis_points()?))
    }

    /// Free shipping: no discount on the goods, the host zeroes its own shipping total.
    #[must_use]
    pub fn free_shipping() -> Self {
        Self::new(DiscountType::FreeShipping, 0)
    }

    /// With the code `code` (normalised when stored).
    #[must_use]
    pub fn code(mut self, code: impl Into<String>) -> Self {
        self.code = Some(code.into());
        self
    }

    /// Locked to `currency`.
    #[must_use]
    pub fn currency(mut self, currency: Currency) -> Self {
        self.currency = Some(currency);
        self
    }

    /// With a global cap; `0` is unlimited.
    #[must_use]
    pub fn max_usage(mut self, max_usage: i64) -> Self {
        self.max_usage = max_usage;
        self
    }

    /// With a minimum spend (it locks an unlocked coupon to its currency).
    #[must_use]
    pub fn minimum_spend(mut self, minimum_spend: Money) -> Self {
        self.minimum_spend = Some(minimum_spend);
        self
    }

    /// With a cap on the discount (it locks an unlocked coupon to its currency).
    #[must_use]
    pub fn max_discount(mut self, max_discount: Money) -> Self {
        self.max_discount = Some(max_discount);
        self
    }

    /// The currency the coupon is locked to: the explicit one, else the minimum spend's, else
    /// the cap's, else none.
    #[must_use]
    pub fn locked_currency(&self) -> Option<Currency> {
        self.currency
            .clone()
            .or_else(|| self.minimum_spend.as_ref().map(|money| money.currency().clone()))
            .or_else(|| self.max_discount.as_ref().map(|money| money.currency().clone()))
    }

    /// Refuses a definition that breaks a coupon invariant; `code` is the code the coupon will
    /// hold (generated or normalised).
    ///
    /// # Errors
    ///
    /// [`CouponsError::BlankCode`], [`CouponsError::FixedWithoutCurrency`],
    /// [`CouponsError::NegativeValue`], [`CouponsError::PercentOutOfRange`] or
    /// [`CouponsError::NegativeMaxDiscount`].
    pub fn assert_valid(&self, code: &str) -> Result<()> {
        if code.is_empty() {
            return Err(CouponsError::BlankCode);
        }
        if self.kind == DiscountType::Fixed {
            if self.locked_currency().is_none() {
                return Err(CouponsError::FixedWithoutCurrency { code: code.to_owned() });
            }
            if self.value < 0 {
                return Err(CouponsError::NegativeValue { value: self.value });
            }
        }
        if self.kind == DiscountType::Percentage && !(0..=10_000).contains(&self.value) {
            return Err(CouponsError::PercentOutOfRange {
                basis_points: self.value,
            });
        }
        if let Some(cap) = &self.max_discount
            && cap.is_negative()
        {
            return Err(CouponsError::NegativeMaxDiscount {
                max_discount: cap.clone(),
            });
        }
        Ok(())
    }
}

/// What to redeem (the PHP `RedeemCouponData`): a coupon, against a price, optionally for a
/// redeemer.
#[derive(Debug, Clone)]
pub struct RedeemCoupon {
    /// The coupon.
    pub coupon: CouponRef,
    /// The price the discount comes off, in the cart's own currency.
    pub price: Money,
    /// Who redeems it; named, it counts against the per-redeemer cap.
    pub redeemer: Option<ModelRef>,
}

impl RedeemCoupon {
    /// Redeems `coupon` against `price`, without a redeemer.
    pub fn new(coupon: impl Into<CouponRef>, price: Money) -> Self {
        Self {
            coupon: coupon.into(),
            price,
            redeemer: None,
        }
    }

    /// For `redeemer`.
    #[must_use]
    pub fn redeemer(mut self, redeemer: ModelRef) -> Self {
        self.redeemer = Some(redeemer);
        self
    }
}

/// What a redemption did (the PHP `RedemptionResult`).
#[derive(Debug, Clone)]
pub struct RedemptionResult {
    /// The coupon as it stands after the redemption.
    pub coupon: Coupon,
    /// What it took off the price.
    pub discount: Money,
    /// The price minus the discount.
    pub total: Money,
    /// Who redeemed it, if anyone was named.
    pub redeemer: Option<ModelRef>,
    /// Whether the host should zero its shipping total.
    pub free_shipping: bool,
}
