//! The package's events, with the PHP twin's names and payloads. Redeemers travel as
//! `{type, id}` references ([`ModelRef`]), never as type paths.
//!
//! Every event but [`CouponRedemptionFailed`] waits for the outermost transaction to commit and
//! is dropped with a rollback, as its PHP twin implements `ShouldDispatchAfterCommit`.
//! [`CouponRedemptionFailed`] runs its listeners at once, inside a host's transaction too: the
//! attempt happened whether or not anything commits. It fires after the redemption's own
//! transaction ends, so its listeners' writes are not rolled back with the refusal.

use laravel::event::Event;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::data::RedemptionResult;
use crate::enums::RedemptionFailureReason;
use crate::models::Coupon;

/// A coupon was created (not quietly).
#[derive(Debug, Clone, Event)]
pub struct CouponCreated {
    /// The coupon.
    pub coupon: Coupon,
}

/// A redemption succeeded.
#[derive(Debug, Clone, Event)]
pub struct CouponRedeemed {
    /// The coupon after the redemption.
    pub coupon: Coupon,
    /// What the redemption did.
    pub result: RedemptionResult,
}

/// A redemption consumed the last use of a capped coupon; fires exactly once, after
/// [`CouponRedeemed`].
#[derive(Debug, Clone, Event)]
pub struct CouponExhausted {
    /// The coupon.
    pub coupon: Coupon,
}

/// A redemption attempt was refused (for fraud and analytics hooks).
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct CouponRedemptionFailed {
    /// The attempted code: the normalised code for an unknown one, the coupon's own otherwise.
    pub code: String,
    /// Why it was refused.
    pub reason: RedemptionFailureReason,
    /// Who tried, when named.
    pub redeemer: Option<ModelRef>,
}

/// A coupon was revoked (expired at once); reversible, the row stays.
#[derive(Debug, Clone, Event)]
pub struct CouponRevoked {
    /// The coupon.
    pub coupon: Coupon,
}
