//! The recording fake: no rows, no events, PHP's in-memory rules.

mod common;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use common::Customer;
use coupons_for_rust_laravel::data::CreateCoupon;
use coupons_for_rust_laravel::{
    Coupon, CouponCreated, CouponRedeemed, CouponsApi, CouponsError, CouponsFake, DiscountType, HasCoupons, Redeemable,
    RedemptionFailureReason, coupon_code, coupons,
};
use laravel::event;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::validation::{Rule, Rules};
use money_for_rust_laravel::{Money, Percentage};
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::json;

fn eur(minor: i64) -> Money {
    Money::of_minor(minor, "EUR").expect("money")
}

fn fake(app: &Application) -> Arc<CouponsFake> {
    let fake = Arc::new(CouponsFake::new());
    app.swap_as(Arc::clone(&fake) as Arc<dyn CouponsApi>);
    fake
}

#[track_caller]
fn fails(assertion: impl FnOnce(), message: &str) {
    let panic = catch_unwind(AssertUnwindSafe(assertion)).expect_err("the assertion should fail");
    let text = panic
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| panic.downcast_ref::<&str>().map(|text| (*text).to_owned()))
        .unwrap_or_default();
    assert!(text.contains(message), "{text}");
}

#[laravel::test(app = common::create)]
async fn it_records_without_touching_the_database(app: Application) -> laravel::Result<()> {
    let events = event::fake().only::<CouponCreated>().only::<CouponRedeemed>();
    let fake = fake(&app);
    fake.assert_nothing_created();
    fake.assert_nothing_redeemed();

    let coupon = coupons()
        .await?
        .create(CreateCoupon::percentage(&Percentage::of(10)?)?.code("fake10"))
        .await?;
    let auto = coupons().await?.create(CreateCoupon::free_shipping()).await?;
    let result = coupon_code("FAKE10").redeem(eur(1000), None).await?;

    assert_eq!(coupon.code, "FAKE10");
    assert_eq!(auto.code, "FAKE-2");
    assert!(!coupon.exists());
    assert_eq!(result.discount, eur(100));
    assert_eq!(result.total, eur(900));
    assert_eq!(Coupon::query().count().await?, 0);
    events.assert_nothing_dispatched();
    fake.assert_created();
    fake.assert_created_matching(|coupon| coupon.code == "FAKE10");
    fake.assert_redeemed(None);
    fake.assert_redeemed(Some(" fake10"));
    fake.assert_redeemed_matching(None, |result| result.discount == eur(100));
    fake.assert_not_redeemed("OTHER");
    fails(
        || fake.assert_created_matching(|coupon| coupon.code == "NOPE"),
        "matching the callback",
    );
    fails(|| fake.assert_redeemed(Some("OTHER")), "Expected a matching redemption");
    fails(
        || fake.assert_not_redeemed("fake10"),
        "Expected coupon \"FAKE10\" not to be redeemed",
    );
    fails(|| fake.assert_nothing_redeemed(), "Expected no redemptions");
    fails(|| fake.assert_nothing_created(), "Expected no coupons to be created");
    assert_eq!(fake.created().len(), 2);
    assert_eq!(fake.redeemed().len(), 1);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn an_unknown_code_is_a_fresh_unrestricted_coupon(app: Application) -> laravel::Result<()> {
    let fake = fake(&app);
    let api = coupons().await?;
    assert_eq!(api.check("whatever".into(), Some(eur(100)), None).await?, None);
    let result = api.redeem("whatever".into(), eur(100), None).await?;
    assert_eq!(result.discount, eur(0));
    assert_eq!(result.coupon.code, "WHATEVER");
    assert!(!api.exists("whatever").await?);
    assert_eq!(api.redeemable().count().await?, 0);
    fake.assert_redeemed(Some("whatever"));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn uses_are_consumed_like_the_real_manager(app: Application) -> laravel::Result<()> {
    let fake = fake(&app);
    let ada = create!(Customer { name: "Ada" }).await?;
    let api = coupons().await?;
    api.create(CreateCoupon::free_shipping().code("ONCE").max_usage(1))
        .await?;

    assert!(!ada.redeem_coupon("ONCE", eur(100)).await?.discount.is_positive());
    let refused = ada.redeem_coupon("ONCE", eur(100)).await?;
    assert_eq!(refused.total, eur(100));
    assert_eq!(
        api.check("ONCE".into(), None, None).await?,
        Some(RedemptionFailureReason::AtMaxUsage)
    );
    fake.assert_redemption_failed("once", Some(RedemptionFailureReason::AtMaxUsage));
    fake.assert_redemption_failed("once", None);
    fails(
        || fake.assert_redemption_failed("other", None),
        "Expected a failed redemption for coupon \"OTHER\"",
    );
    assert_eq!(fake.redeemed().len(), 1);
    assert_eq!(fake.failed().len(), 1);

    // A database row gets the real checks: one nobody activated is refused.
    let row = Coupon::factory()
        .percentage(1000)
        .max_usage_per_redeemer(1)
        .create()
        .await?;
    assert_eq!(
        api.check((&row).into(), None, None).await?,
        Some(RedemptionFailureReason::Expired)
    );
    let active = Coupon::factory()
        .active()
        .percentage(1000)
        .max_usage_per_redeemer(1)
        .create()
        .await?;
    ada.redeem_coupon(&active, eur(1000)).await?;
    assert_eq!(
        api.check(active.code.as_str().into(), None, Some(ModelRef::of(&ada)))
            .await?,
        Some(RedemptionFailureReason::AlreadyRedeemed)
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_redeemer_key_the_build_cannot_store_is_refused_like_the_real_manager(
    app: Application,
) -> laravel::Result<()> {
    let fake = fake(&app);
    let api = coupons().await?;
    api.create(CreateCoupon::free_shipping().code("OPEN")).await?;
    let guest = ModelRef::new("Guest", "abc");

    let checked = api.check("OPEN".into(), None, Some(guest.clone())).await;
    assert!(matches!(checked, Err(CouponsError::UnsupportedKey(_))), "{checked:?}");
    let redeemed = api.redeem("OPEN".into(), eur(100), Some(guest)).await;
    assert!(matches!(redeemed, Err(CouponsError::UnsupportedKey(_))), "{redeemed:?}");
    fake.assert_nothing_redeemed();
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_faked_redemption_returns_the_coupon_after_the_use(app: Application) -> laravel::Result<()> {
    let _fake = fake(&app);
    let api = coupons().await?;
    api.create(CreateCoupon::free_shipping().code("TWICE").max_usage(2))
        .await?;
    let row = Coupon::factory()
        .active()
        .percentage(1000)
        .max_usage(3)
        .usage(1)
        .create()
        .await?;

    let first = api.redeem("TWICE".into(), eur(100), None).await?;
    assert_eq!((first.coupon.usage, first.coupon.remaining_usage()), (1, Some(1)));
    let second = api.redeem("TWICE".into(), eur(100), None).await?;
    assert_eq!((second.coupon.usage, second.coupon.remaining_usage()), (2, Some(0)));
    // A refusal reports the coupon as it stands.
    let refused = api.redeem("TWICE".into(), eur(100), None).await?;
    assert_eq!(refused.coupon.usage, 2);

    let by_row = api.redeem((&row).into(), eur(100), None).await?;
    assert_eq!((by_row.coupon.usage, by_row.coupon.remaining_usage()), (2, Some(1)));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn faked_coupons_keep_their_lock_minimum_and_cap(app: Application) -> laravel::Result<()> {
    let _fake = fake(&app);
    let api = coupons().await?;
    api.create(
        CreateCoupon::percentage(&Percentage::of(50)?)?
            .code("HALF")
            .minimum_spend(eur(2000))
            .max_discount(eur(500)),
    )
    .await?;

    assert_eq!(api.preview("HALF".into(), eur(4000)).await?, eur(500));
    assert_eq!(
        api.preview("HALF".into(), Money::of_minor(4000, "USD")?).await?.minor(),
        "0"
    );
    assert_eq!(
        api.check("HALF".into(), Some(eur(1999)), None).await?,
        Some(RedemptionFailureReason::MinimumSpendNotMet)
    );
    assert_eq!(
        api.check("HALF".into(), Some(Money::of_minor(4000, "USD")?), None)
            .await?,
        Some(RedemptionFailureReason::CurrencyMismatch)
    );
    assert_eq!(api.redeem("HALF".into(), eur(4000), None).await?.discount, eur(500));

    let invalid = api
        .create(CreateCoupon::new(DiscountType::Fixed, 100).code("BAD"))
        .await;
    assert!(matches!(invalid, Err(CouponsError::FixedWithoutCurrency { .. })));
    let taken = api.create(CreateCoupon::free_shipping().code("half")).await;
    assert!(matches!(taken, Err(CouponsError::CodeTaken { .. })));
    Coupon::factory().code("ROW").create().await?;
    let taken = api.create(CreateCoupon::free_shipping().code("row")).await;
    assert!(matches!(taken, Err(CouponsError::CodeTaken { .. })));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn revokes_sweeps_and_prunes_are_recorded_not_written(app: Application) -> laravel::Result<()> {
    let fake = fake(&app);
    fake.assert_nothing_revoked();
    fake.assert_nothing_pruned();
    fails(
        || fake.assert_revoked(None),
        "Expected a coupon to be revoked, but none were.",
    );
    fails(|| fake.assert_expired_all(), "Expected expire_all() to be called");
    let api = coupons().await?;
    api.create(CreateCoupon::free_shipping().code("MEM")).await?;
    api.create(CreateCoupon::free_shipping().code("KEEP")).await?;
    let row = Coupon::factory().active().percentage(1000).code("ROW").create().await?;

    let revoked = coupon_code("mem").revoke().await?;
    assert!(revoked.is_expired());
    assert_eq!(
        api.check("MEM".into(), None, None).await?,
        Some(RedemptionFailureReason::Expired)
    );
    coupon_code(&row).revoke().await?;
    let stored = Coupon::query()
        .filter(Coupon::id.eq(row.id))
        .first()
        .await?
        .expect("row");
    assert!(stored.expires_at.is_none());
    fake.assert_revoked(Some("mem"));
    fake.assert_revoked(Some("ROW"));
    fails(
        || fake.assert_revoked(Some("other")),
        "Expected coupon \"OTHER\" to be revoked",
    );
    fails(|| fake.assert_nothing_revoked(), "Expected no coupons to be revoked");
    assert_eq!(fake.revoked().len(), 2);

    assert_eq!(api.expire_all(None).await?, 1);
    fake.assert_expired_all();
    assert_eq!(
        api.check("KEEP".into(), None, None).await?,
        Some(RedemptionFailureReason::Expired)
    );

    assert_eq!(api.prune(7, true).await?, 0);
    fake.assert_pruned(None, None);
    fake.assert_pruned(Some(7), Some(true));
    fails(|| fake.assert_pruned(Some(30), None), "Expected a matching prune");
    fails(|| fake.assert_nothing_pruned(), "Expected no prune");
    assert_eq!(Coupon::query().count().await?, 1);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_fresh_fake_has_nothing_bulk_expired(app: Application) -> laravel::Result<()> {
    let fake = fake(&app);
    coupons().await?.expire_all(Some("x")).await?;
    fails(|| fake.assert_nothing_revoked(), "but expire_all() was called");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_rule_validates_through_the_fake(app: Application) -> laravel::Result<()> {
    let fake = fake(&app);
    coupons()
        .await?
        .create(CreateCoupon::free_shipping().code("USED").max_usage(1))
        .await?;
    coupon_code("USED").redeem(eur(100), None).await?;
    let rules = Rules::new().field("code", [Rule::custom(Redeemable::new())]);
    let input = json!({"code": "USED"});
    let error = rules
        .validate(input.as_object().expect("object"))
        .await
        .expect_err("refused");
    assert!(error.to_string().contains("usage limit") || format!("{error:?}").contains("usage limit"));
    fake.assert_redeemed(Some("USED"));
    Ok(())
}
