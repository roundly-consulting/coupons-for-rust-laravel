//! A listener that fails after a coupon write is stored (`CouponRedeemed`, `CouponExhausted`,
//! `CouponCreated`, `CouponRevoked`) is reported, never returned: the write happened, so a caller
//! must not retry it (a second use of the coupon, a second coupon with the code). A refusal's
//! `CouponRedemptionFailed` runs after the redemption's transaction, so its listeners' writes stay
//! and a failing one never replaces the refusal.

mod common;

use common::Customer;
use coupons_for_rust_laravel::CouponRef;
use coupons_for_rust_laravel::data::CreateCoupon;
use coupons_for_rust_laravel::{
    Coupon, CouponCreated, CouponExhausted, CouponRedeemed, CouponRedemptionFailed, CouponRevoked, CouponsError,
    coupon_code, coupons,
};
use laravel::event::Event;
use laravel::model::create;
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

/// Records every refusal as a customer row, the way an audit listener would.
async fn failed_is_recorded(event: Event<CouponRedemptionFailed>) -> laravel::Result<()> {
    create!(Customer {
        name: format!("refused {}", event.code)
    })
    .await?;
    Ok(())
}

async fn failed_fails(_event: Event<CouponRedemptionFailed>) -> laravel::Result<()> {
    Err(laravel::Error::msg("listener failed"))
}

fn recording_failed_listener() -> Application {
    common::configure()
        .with_events(|events, _| {
            events.listen(failed_is_recorded);
        })
        .create()
}

fn failing_failed_listener() -> Application {
    common::configure()
        .with_events(|events, _| {
            events.listen(failed_fails);
        })
        .create()
}

#[laravel::test(app = recording_failed_listener)]
async fn a_refusal_listener_keeps_its_writes_for_every_reason(_app: Application) -> laravel::Result<()> {
    let api = coupons().await?;
    Coupon::factory()
        .active()
        .expired()
        .percentage(1000)
        .code("OLD")
        .create()
        .await?;
    let mut pruned = Coupon::factory()
        .active()
        .percentage(1000)
        .code("GONE")
        .create()
        .await?;

    let expired = api.redeem("OLD".into(), Money::of_minor(100, "EUR")?, None).await;
    assert!(matches!(expired, Err(CouponsError::Expired { .. })), "{expired:?}");
    // A row that is pruned between the lookup and the lock: the in-transaction not-found.
    pruned.trash().await?;
    let gone = api
        .redeem(CouponRef::from(pruned), Money::of_minor(100, "EUR")?, None)
        .await;
    assert!(matches!(gone, Err(CouponsError::NotFound { .. })), "{gone:?}");
    let unknown = api.redeem("NOPE".into(), Money::of_minor(100, "EUR")?, None).await;
    assert!(matches!(unknown, Err(CouponsError::NotFound { .. })), "{unknown:?}");

    let names: Vec<String> = Customer::query()
        .get()
        .await?
        .into_iter()
        .map(|customer| customer.name)
        .collect();
    assert_eq!(names, ["refused OLD", "refused GONE", "refused NOPE"]);
    Ok(())
}

#[laravel::test(app = failing_failed_listener)]
async fn a_failing_refusal_listener_never_replaces_the_refusal(_app: Application) -> laravel::Result<()> {
    let api = coupons().await?;
    Coupon::factory()
        .active()
        .expired()
        .percentage(1000)
        .code("OLD")
        .create()
        .await?;

    let expired = api.redeem("OLD".into(), Money::of_minor(100, "EUR")?, None).await;
    assert!(matches!(expired, Err(CouponsError::Expired { .. })), "{expired:?}");
    let unknown = api.redeem("NOPE".into(), Money::of_minor(100, "EUR")?, None).await;
    assert!(matches!(unknown, Err(CouponsError::NotFound { .. })), "{unknown:?}");
    Ok(())
}
