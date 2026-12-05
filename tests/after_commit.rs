//! A listener that fails after a coupon write is stored (`CouponRedeemed`, `CouponExhausted`,
//! `CouponCreated`, `CouponRevoked`) is reported, never returned: the write happened, so a caller
//! must not retry it (a second use of the coupon, a second coupon with the code).

mod common;

use coupons_for_rust_laravel::CouponRef;
use coupons_for_rust_laravel::data::CreateCoupon;
use coupons_for_rust_laravel::{
    Coupon, CouponCreated, CouponExhausted, CouponRedeemed, CouponRevoked, CouponsError, coupon_code, coupons,
};
use laravel::event::Event;
use laravel::testing::prelude::*;
use money_for_rust_laravel::Money;

async fn redeemed_fails(_event: Event<CouponRedeemed>) -> laravel::Result<()> {
    Err(laravel::Error::msg("listener failed"))
}

async fn exhausted_fails(_event: Event<CouponExhausted>) -> laravel::Result<()> {
    Err(laravel::Error::msg("listener failed"))
}

async fn created_fails(_event: Event<CouponCreated>) -> laravel::Result<()> {
    Err(laravel::Error::msg("listener failed"))
}

async fn revoked_fails(_event: Event<CouponRevoked>) -> laravel::Result<()> {
    Err(laravel::Error::msg("listener failed"))
}

fn failing_redeem_listeners() -> Application {
    common::configure()
        .with_events(|events, _| {
            events.listen(redeemed_fails);
            events.listen(exhausted_fails);
        })
        .create()
}

fn failing_write_listeners() -> Application {
    common::configure()
        .with_events(|events, _| {
            events.listen(created_fails);
            events.listen(revoked_fails);
        })
        .create()
}

#[laravel::test(app = failing_redeem_listeners)]
async fn a_failing_listener_never_fails_a_stored_redemption(_app: Application) -> laravel::Result<()> {
    Coupon::factory()
        .active()
        .percentage(1000)
        .code("ONCE")
        .max_usage(1)
        .create()
        .await?;

    let result = coupon_code("ONCE").redeem(Money::of_minor(5000, "EUR")?, None).await?;

    assert_eq!(result.total, Money::of_minor(4500, "EUR")?);
    let stored = Coupon::live()
        .filter(Coupon::with_code("ONCE"))
        .first()
        .await?
        .expect("stored");
    assert_eq!(stored.usage, 1);
    let again = coupon_code("ONCE").redeem(Money::of_minor(5000, "EUR")?, None).await;
    assert!(matches!(again, Err(CouponsError::AtMaxUsage { .. })), "{again:?}");
    Ok(())
}

#[laravel::test(app = failing_write_listeners)]
async fn a_failing_listener_never_fails_a_stored_coupon_or_revocation(_app: Application) -> laravel::Result<()> {
    let api = coupons().await?;
    let coupon = api.create(CreateCoupon::free_shipping().code("MADE")).await?;
    assert_eq!(coupon.code, "MADE");
    let taken = api.create(CreateCoupon::free_shipping().code("MADE")).await;
    assert!(matches!(taken, Err(CouponsError::CodeTaken { .. })), "{taken:?}");

    let revoked = api.revoke(CouponRef::from(coupon)).await?;
    assert!(revoked.is_expired());
    Ok(())
}
