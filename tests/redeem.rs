//! Redemption: discounts, usage, tracked rows, refusals in order, and events.

mod common;

use std::sync::{Arc, Mutex};

use common::Customer;
use coupons_for_rust_laravel::{
    Coupon, CouponExhausted, CouponRedeemed, CouponRedemption, CouponRedemptionFailed, CouponsError, HasCoupons,
    RedemptionFailureReason, coupon_code, coupons,
};
use laravel::event;
use laravel::model::create;
use laravel::testing::prelude::*;
use money_for_rust_laravel::Money;
use package_toolkit_for_rust_laravel::reference::ModelRef;

fn eur(minor: i64) -> Money {
    Money::of_minor(minor, "EUR").unwrap_or_else(|error| panic!("{error}"))
}

async fn summer() -> laravel::Result<Coupon> {
    Coupon::factory()
        .active()
        .percentage(2500)
        .code("SUMMER")
        .create()
        .await
}

#[laravel::test(app = common::create)]
async fn a_percentage_coupon_redeems_by_code_and_counts_the_use(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let events = event::fake().only::<CouponRedeemed>();
    summer().await?;

    let result = coupons().await?.redeem(" summer ".into(), eur(8000), None).await?;

    assert_eq!(result.discount, eur(2000));
    assert_eq!(result.total, eur(6000));
    assert!(!result.free_shipping);
    assert_eq!(result.coupon.usage, 1);
    assert_eq!(result.redeemer, None);
    events.assert_dispatched_times::<CouponRedeemed>(1);
    // A guest redemption records no row.
    assert_eq!(CouponRedemption::query().count().await?, 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn usage_goes_up_with_a_relative_write(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let coupon = summer().await?;
    let statements = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen = Arc::clone(&statements);
    laravel::db::listen(move |query| {
        if let Ok(mut seen) = seen.lock() {
            seen.push(query.sql.clone());
        }
    });

    coupon_code(&coupon).redeem(eur(1000), None).await?;

    let statements = statements.lock().map_or_else(|_| Vec::new(), |seen| seen.clone());
    assert!(
        statements
            .iter()
            .any(|sql| sql.contains("\"usage\" = \"usage\" + ") || sql.contains("`usage` = `usage` + ")),
        "{statements:#?}"
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_fixed_coupon_redeems_by_row_and_clamps_to_the_price(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = create!(Customer { name: "Ada" }).await?;
    let coupon = Coupon::factory().active().fixed(1500, Some("EUR")).create().await?;

    let result = ada.redeem_coupon(&coupon, eur(1000)).await?;

    assert_eq!(result.discount, eur(1000));
    assert_eq!(result.total, eur(0));
    let redemption = CouponRedemption::query().first().await?.expect("no redemption row");
    assert_eq!(redemption.discount()?, eur(1000));
    assert_eq!(redemption.redeemer(), Some(ModelRef::of(&ada)));
    assert_eq!(redemption.coupon_id, coupon.id);
    assert_eq!(redemption.coupon().await?.map(|coupon| coupon.code), Some(coupon.code));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn capped_yen_and_fractional_coupons_redeem_exactly(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let capped = Coupon::factory()
        .active()
        .capped_percentage(5000, Some(eur(500)))
        .create()
        .await?;
    assert_eq!(coupon_code(&capped).redeem(eur(10_000), None).await?.discount, eur(500));

    let yen = Coupon::factory().active().fixed(700, Some("jpy")).create().await?;
    let price = Money::of_minor(1000, "JPY")?;
    assert_eq!(
        coupon_code(&yen).redeem(price, None).await?.discount,
        Money::of_minor(700, "JPY")?
    );

    let fractional = Coupon::factory().active().percentage(1250).create().await?;
    assert_eq!(
        coupon_code(&fractional).redeem(eur(999), None).await?.discount,
        eur(125)
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_free_shipping_coupon_reports_the_intent(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ship = Coupon::factory().active().free_shipping().create().await?;
    let result = coupon_code(&ship).redeem(eur(2500), None).await?;
    assert!(result.free_shipping);
    assert_eq!(result.discount, eur(0));
    assert_eq!(result.total, eur(2500));
    assert!(ship.applies_to_shipping());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn refusals_fire_the_failed_event_and_return_the_php_errors(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let events = event::fake().only::<CouponRedemptionFailed>();
    let ada = create!(Customer { name: "Ada" }).await?;
    let api = coupons().await?;

    let unknown = api.redeem(" nope ".into(), eur(100), Some(ModelRef::of(&ada))).await;
    assert!(matches!(unknown, Err(CouponsError::NotFound { ref code }) if code == "NOPE"));

    let inactive = Coupon::factory().percentage(1000).code("SLEEPY").create().await?;
    let error = api.redeem("sleepy".into(), eur(100), None).await.expect_err("refused");
    assert!(error.is_not_redeemable());
    assert_eq!(error.to_string(), "Coupon [SLEEPY] is expired or not yet active.");

    let expired = Coupon::factory().active().expired().percentage(1000).create().await?;
    assert!(matches!(
        api.redeem((&expired).into(), eur(100), None).await,
        Err(CouponsError::Expired { .. })
    ));

    let full = Coupon::factory()
        .active()
        .percentage(1000)
        .max_usage(2)
        .usage(2)
        .create()
        .await?;
    assert!(matches!(
        api.redeem((&full).into(), eur(100), None).await,
        Err(CouponsError::AtMaxUsage { .. })
    ));

    let minimum = Coupon::factory()
        .active()
        .percentage(1000)
        .with_minimum_spend(eur(5000))
        .code("BIG")
        .create()
        .await?;
    let error = api.redeem("BIG".into(), eur(4999), None).await.expect_err("refused");
    assert_eq!(error.to_string(), "Coupon [BIG] requires a minimum spend of 50.00 EUR.");
    assert_eq!(error.reason(), Some(RedemptionFailureReason::MinimumSpendNotMet));

    let error = api
        .redeem((&minimum).into(), Money::of_minor(9000, "USD")?, None)
        .await
        .expect_err("refused");
    assert_eq!(
        error.to_string(),
        "Coupon [BIG] is locked to EUR and cannot apply to USD."
    );

    events.assert_dispatched_times::<CouponRedemptionFailed>(6);
    events.assert_dispatched_where::<CouponRedemptionFailed>(|event| {
        event.code == "NOPE"
            && event.reason == RedemptionFailureReason::NotFound
            && event.redeemer == Some(ModelRef::of(&ada))
    });
    assert_eq!(
        Coupon::query()
            .filter(Coupon::id.eq(inactive.id))
            .first()
            .await?
            .map(|c| c.usage),
        Some(0)
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_per_redeemer_cap_stops_only_that_redeemer(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = create!(Customer { name: "Ada" }).await?;
    let lin = create!(Customer { name: "Lin" }).await?;
    let coupon = Coupon::factory()
        .active()
        .percentage(1000)
        .max_usage_per_redeemer(1)
        .code("ONCE")
        .create()
        .await?;

    ada.redeem_coupon("ONCE", eur(1000)).await?;
    let again = ada.redeem_coupon("ONCE", eur(1000)).await;
    assert!(matches!(again, Err(CouponsError::AlreadyRedeemed { .. })));
    lin.redeem_coupon("ONCE", eur(1000)).await?;
    // A guest skips the per-redeemer cap.
    coupon_code("ONCE").redeem(eur(1000), None).await?;

    assert_eq!(coupon.usage_by(&ModelRef::of(&ada)).await?, 1);
    assert_eq!(coupon.remaining_usage_for(&ModelRef::of(&ada)).await?, Some(0));
    assert!(ada.has_redeemed(" once").await?);
    assert!(!ada.has_redeemed("").await?);
    assert_eq!(ada.coupon_redemptions()?.count().await?, 1);
    assert!(!coupon.is_redeemable_by(Some(&ModelRef::of(&ada)), None).await?);
    assert!(!coupon.is_redeemable_by(Some(&ModelRef::of(&lin)), None).await?);
    Ok(())
}

#[laravel::test(app = common::create_untracked)]
async fn untracked_redemptions_write_no_rows_and_skip_the_per_redeemer_cap(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = create!(Customer { name: "Ada" }).await?;
    let coupon = Coupon::factory()
        .active()
        .percentage(1000)
        .max_usage_per_redeemer(1)
        .create()
        .await?;

    ada.redeem_coupon(&coupon, eur(1000)).await?;
    ada.redeem_coupon(&coupon, eur(1000)).await?;

    assert_eq!(CouponRedemption::query().count().await?, 0);
    assert_eq!(coupon.remaining_usage_for(&ModelRef::of(&ada)).await?, None);
    assert!(!coupon.is_at_maximum_usage_for(&ModelRef::of(&ada)).await?);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_last_use_fires_exhausted_exactly_once(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let events = event::fake().only::<CouponExhausted>();
    let coupon = Coupon::factory()
        .active()
        .percentage(1000)
        .max_usage(2)
        .create()
        .await?;

    coupon_code(&coupon).redeem(eur(1000), None).await?;
    events.assert_not_dispatched::<CouponExhausted>();
    coupon_code(&coupon).redeem(eur(1000), None).await?;
    assert!(coupon_code(&coupon).redeem(eur(1000), None).await.is_err());

    events.assert_dispatched_times::<CouponExhausted>(1);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_coupon_pruned_after_lookup_is_not_found(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mut coupon = summer().await?;
    let stale = coupon.clone();
    coupon.trash().await?;

    let error = coupon_code(stale).redeem(eur(1000), None).await.expect_err("refused");
    assert_eq!(error.to_string(), "No coupon found for code [SUMMER].");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_redemption_rolled_back_by_the_host_fires_nothing(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let events = event::fake().only::<CouponRedeemed>();
    let coupon = summer().await?;

    let outcome = laravel::db::transaction(async |_| {
        coupon_code("SUMMER").redeem(eur(1000), None).await?;
        Err::<(), laravel::Error>(CouponsError::BlankCode.into())
    })
    .await;

    assert!(outcome.is_err());
    events.assert_not_dispatched::<CouponRedeemed>();
    let fresh = Coupon::query()
        .filter(Coupon::id.eq(coupon.id))
        .first()
        .await?
        .expect("gone");
    assert_eq!(fresh.usage, 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_string_keyed_redeemer_is_refused_while_tracking(app: Application) -> laravel::Result<()> {
    let _ = &app;
    summer().await?;
    let guest = ModelRef {
        kind: "Guest".into(),
        id: package_toolkit_for_rust_laravel::reference::RefKey::String("abc".into()),
    };
    let error = coupon_code("SUMMER")
        .redeem(eur(100), Some(guest.clone()))
        .await
        .expect_err("refused");
    assert!(matches!(error, CouponsError::UnsupportedKey(_)));
    // `check()` and everything built on it refuse the key alike, though the coupon has no
    // per-redeemer cap: it never answers "redeemable" for a redemption that would fail.
    let checked = coupon_code("SUMMER").check(None, Some(guest.clone())).await;
    assert!(matches!(checked, Err(CouponsError::UnsupportedKey(_))), "{checked:?}");
    let unknown = coupon_code("NOPE").check(None, Some(guest.clone())).await;
    assert!(matches!(unknown, Err(CouponsError::UnsupportedKey(_))), "{unknown:?}");
    let summer = Coupon::live()
        .filter(Coupon::with_code("SUMMER"))
        .first()
        .await?
        .expect("live");
    let redeemable = summer.is_redeemable_by(Some(&guest), None).await;
    assert!(
        matches!(redeemable, Err(CouponsError::UnsupportedKey(_))),
        "{redeemable:?}"
    );
    Ok(())
}

#[laravel::test(app = common::create_untracked)]
async fn a_string_keyed_redeemer_is_fine_while_untracked(app: Application) -> laravel::Result<()> {
    let _ = &app;
    summer().await?;
    let guest = ModelRef::new("Guest", "abc");
    assert_eq!(coupon_code("SUMMER").check(None, Some(guest.clone())).await?, None);
    coupon_code("SUMMER").redeem(eur(100), Some(guest)).await?;
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_redeemer_key_counts_only_in_its_canonical_spelling(app: Application) -> laravel::Result<()> {
    let _ = &app;
    summer().await?;
    for odd in ["05", "+5", " 5"] {
        let redeemer = coupons_for_rust_laravel::ModelRef::new("user", odd);
        let error = coupon_code("SUMMER")
            .redeem(eur(100), Some(redeemer))
            .await
            .expect_err("refused");
        assert!(matches!(error, CouponsError::UnsupportedKey(_)), "{odd}: {error:?}");
    }
    let spelled = coupons_for_rust_laravel::ModelRef::new("user", "5");
    coupon_code("SUMMER").redeem(eur(100), Some(spelled)).await?;
    Ok(())
}
