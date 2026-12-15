//! The package's one error type, with the PHP twin's exception messages.

use money_for_rust_laravel::{Money, MoneyError};
use package_toolkit_for_rust_laravel::config::ConfigError;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::enums::RedemptionFailureReason;

/// Everything the coupons API can fail with. Each variant is one of the PHP twin's exception
/// factories (named in its doc), with the same message. The PHP `CouponNotRedeemable` family
/// (expired, at max usage, already redeemed, currency mismatch, minimum spend) answers
/// [`is_not_redeemable`](Self::is_not_redeemable).
#[derive(Debug, Clone, thiserror::Error, laravel::errors::Status)]
#[non_exhaustive]
pub enum CouponsError {
    /// `CouponNotFound`: no live coupon holds the code.
    #[error("No coupon found for code [{code}].")]
    #[status(404)]
    NotFound {
        /// The code looked up.
        code: String,
    },

    /// `CouponCodeTaken`: a live coupon already holds the explicit code.
    #[error("Coupon code [{code}] is already taken.")]
    #[status(409)]
    CodeTaken {
        /// The normalised code.
        code: String,
    },

    /// `CouponExpired`: the coupon is past its expiry or not yet active.
    #[error("Coupon [{code}] is expired or not yet active.")]
    #[status(422)]
    Expired {
        /// The coupon's code.
        code: String,
    },

    /// `CouponAtMaxUsage`: the coupon reached its global usage cap.
    #[error("Coupon [{code}] has reached its maximum usage.")]
    #[status(422)]
    AtMaxUsage {
        /// The coupon's code.
        code: String,
    },

    /// `CouponAlreadyRedeemed`: the redeemer reached their per-redeemer cap.
    #[error("Coupon [{code}] has already been redeemed the maximum number of times by this redeemer.")]
    #[status(422)]
    AlreadyRedeemed {
        /// The coupon's code.
        code: String,
    },

    /// `CurrencyMismatch` (coupons): the coupon is locked to another currency than the price.
    #[error("Coupon [{code}] is locked to {expected} and cannot apply to {actual}.")]
    #[status(422)]
    CurrencyMismatch {
        /// The coupon's code.
        code: String,
        /// The coupon's currency.
        expected: String,
        /// The price's currency.
        actual: String,
    },

    /// `MinimumSpendNotMet`: the price is below the coupon's minimum spend.
    #[error("Coupon [{code}] requires a minimum spend of {minimum_spend}.")]
    #[status(422)]
    MinimumSpendNotMet {
        /// The coupon's code.
        code: String,
        /// The minimum spend (zero in the price's currency when the coupon has none).
        minimum_spend: Money,
    },

    /// `InvalidCouponDefinition::blankCode()`.
    #[error("A coupon code cannot be blank.")]
    #[status(422)]
    BlankCode,

    /// `InvalidCouponDefinition::fixedWithoutCurrency()`.
    #[error(
        "Fixed coupon [{code}] must be locked to a currency: its value is an amount of minor units of that currency."
    )]
    #[status(422)]
    FixedWithoutCurrency {
        /// The coupon's code.
        code: String,
    },

    /// `InvalidCouponDefinition::percentOutOfRange()`.
    #[error(
        "A percentage coupon's value is in basis points and must be between 0 and 10000 (0..100 %), {basis_points} given."
    )]
    #[status(422)]
    PercentOutOfRange {
        /// The basis points given.
        basis_points: i64,
    },

    /// `InvalidCouponDefinition::negativeValue()`.
    #[error("A fixed coupon's value is an amount of minor units and cannot be negative, {value} given.")]
    #[status(422)]
    NegativeValue {
        /// The value given.
        value: i64,
    },

    /// `InvalidCouponDefinition::negativeMaxDiscount()`: a cap below zero, which every redemption
    /// would refuse.
    #[error("A coupon's maximum discount cannot be negative, {max_discount} given.")]
    #[status(422)]
    NegativeMaxDiscount {
        /// The cap given.
        max_discount: Money,
    },

    /// `InvalidCouponConfiguration::invalidCharset()`: the generated-code alphabet is unusable.
    /// The message never contains the alphabet: it is the key space of every generated code.
    #[error("Configuration value [coupons.code.charset] {reason}.")]
    #[status(500)]
    InvalidCharset {
        /// What is wrong with it.
        reason: String,
    },

    /// `InvalidCouponConfiguration::codeSpaceExhausted()`.
    #[error(
        "Could not generate a unique coupon code in {attempts} attempts: the code space set by [coupons.code.length] and [coupons.code.charset] is nearly exhausted. Widen it, or pass an explicit code."
    )]
    #[status(500)]
    CodeSpaceExhausted {
        /// How many candidates were tried.
        attempts: u32,
    },

    /// The PHP `InvalidArgumentException` of a negative prune window.
    #[error("The prune window must be zero days or more, {days} given.")]
    #[status(422)]
    NegativePruneWindow {
        /// The window given.
        days: i64,
    },

    /// A redeemer whose key doesn't fit the redemption columns: integers by default
    /// (`COUPONS_KEY_TYPE=bigint`), UUIDs or ULIDs with the `uuid-keys` / `ulid-keys` feature.
    #[error("Only {} model keys are supported, [{}#{}] given.", crate::keys::described(), .0.kind, .0.id)]
    #[status(422)]
    UnsupportedKey(ModelRef),

    /// A setting the package can't run with (the PHP `InvalidConfigurationException`).
    #[error("{0}")]
    #[status(500)]
    InvalidConfiguration(ConfigError),

    /// A money error: the discount math, a currency lock (`CurrencyMismatch`), or a stored
    /// amount that can't be read.
    #[error(transparent)]
    #[status(422)]
    Money(MoneyError),

    /// A framework error: the database or the container failed.
    #[error("{0}")]
    #[status(500)]
    Framework(laravel::Error),
}

impl CouponsError {
    /// Whether it is one of the reasons a coupon can't be redeemed (the PHP
    /// `CouponNotRedeemable` family).
    #[must_use]
    pub fn is_not_redeemable(&self) -> bool {
        matches!(
            self,
            Self::Expired { .. }
                | Self::AtMaxUsage { .. }
                | Self::AlreadyRedeemed { .. }
                | Self::CurrencyMismatch { .. }
                | Self::MinimumSpendNotMet { .. }
        )
    }

    /// The redemption failure reason this error reports, if it is one.
    #[must_use]
    pub fn reason(&self) -> Option<RedemptionFailureReason> {
        Some(match self {
            Self::NotFound { .. } => RedemptionFailureReason::NotFound,
            Self::CurrencyMismatch { .. } => RedemptionFailureReason::CurrencyMismatch,
            Self::MinimumSpendNotMet { .. } => RedemptionFailureReason::MinimumSpendNotMet,
            Self::Expired { .. } => RedemptionFailureReason::Expired,
            Self::AtMaxUsage { .. } => RedemptionFailureReason::AtMaxUsage,
            Self::AlreadyRedeemed { .. } => RedemptionFailureReason::AlreadyRedeemed,
            _ => return None,
        })
    }

    /// The package error inside a framework error (one that crossed a transaction or a
    /// listener), else the framework error itself.
    #[must_use]
    pub fn lift(error: laravel::Error) -> Self {
        if let Some(coupons) = error.downcast_ref::<Self>() {
            return coupons.clone();
        }
        if let Some(money) = error.downcast_ref::<MoneyError>() {
            return Self::Money(money.clone());
        }
        Self::Framework(error)
    }
}

impl From<laravel::Error> for CouponsError {
    fn from(error: laravel::Error) -> Self {
        Self::lift(error)
    }
}

impl From<MoneyError> for CouponsError {
    fn from(error: MoneyError) -> Self {
        Self::Money(error)
    }
}

impl From<ConfigError> for CouponsError {
    fn from(error: ConfigError) -> Self {
        Self::InvalidConfiguration(error)
    }
}

/// The package error as a framework error, unwrapping a framework error it wrapped (so a unique
/// violation stays recognisable).
pub(crate) fn framework(error: CouponsError) -> laravel::Error {
    match error {
        CouponsError::Framework(inner) => inner,
        other => laravel::Error::from(other),
    }
}

/// The package's result type.
pub type Result<T, E = CouponsError> = std::result::Result<T, E>;
