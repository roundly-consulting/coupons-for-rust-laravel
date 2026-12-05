//! Discount coupons for Laravel Rust: fixed, percentage and free-shipping codes with row-locked
//! redemption limits, per-redeemer caps, minimum spends and exact money math. The twin of
//! `coupons-for-laravel`, sharing its tables and wire formats.
//!
//! The public API comes in three layers that run the same code:
//!
//! - [`coupons()`] and [`coupon_code`]: the facade stand-ins, resolving the [`CouponsApi`]
//!   contract from the container (a test can swap in [`CouponsFake`]);
//! - [`CouponsManager`]: the contract's implementation, for dependency injection;
//! - [`actions`]: the use cases themselves.
//!
//! Redeemers opt in with one line, [`HasCoupons`]; [`Redeemable`] validates a code field.
//!
//! ```ignore
//! Application::configure().with_providers(|providers| {
//!     providers.add(money_for_rust_laravel::MoneyServiceProvider);
//!     providers.add(coupons_for_rust_laravel::CouponsServiceProvider);
//! });
//!
//! impl HasCoupons for User {}
//!
//! let result = user.redeem_coupon("SUMMER", Money::of_minor(8000, "EUR")?).await?;
//! ```

pub mod actions;
pub mod codes;
mod commands;
mod config;
mod contract;
pub mod data;
mod enums;
mod error;
mod events;
mod fake;
mod guard;
mod handle;
mod keys;
mod manager;
mod models;
mod provider;
mod routing;
mod rule;
mod traits;

pub use config::{CouponsConfig, DEFAULT_CHARSET};
pub use contract::CouponsApi;
pub use data::{CouponRef, RedemptionResult};
pub use enums::{DiscountType, RedemptionFailureReason};
pub use error::{CouponsError, Result};
pub use events::{CouponCreated, CouponExhausted, CouponRedeemed, CouponRedemptionFailed, CouponRevoked};
pub use fake::{CouponsFake, FailedRedemption};
pub use handle::{CouponCode, coupon_code, coupons};
pub use keys::{RedeemerId, redeemer_key_type};
pub use manager::CouponsManager;
pub use models::{Coupon, CouponFactory, CouponRedemption, CouponRedemptionFactory};
pub use provider::CouponsServiceProvider;
pub use routing::RoutedCoupon;
pub use rule::Redeemable;
pub use traits::HasCoupons;

// Hosts name redeemers (`ModelRef`) and implement the contract (`async_trait`) without adding the
// toolkit themselves.
pub use package_toolkit_for_rust_laravel::async_trait;
pub use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};

/// The translation namespace: `coupons::messages.not_found`.
pub const NAMESPACE: &str = "coupons";
