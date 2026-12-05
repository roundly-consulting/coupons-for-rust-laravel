//! Revoking, sweeping and pruning coupons, the scopes, and the console commands.

mod common;

use common::Customer;
use coupons_for_rust_laravel::{Coupon, CouponRedemption, CouponRevoked, CouponsError, HasCoupons, coupons};
use laravel::event;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::{Dates, ToSpan};
use money_for_rust_laravel::Money;

fn days_ago(days: i64) -> laravel::time::Timestamp {
    laravel::now().minus(days.days()).timestamp()
}

#[laravel::test(app = common::create)]
async fn a_revoke_expires_now_and_is_reversible(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let events = event::fake().only::<CouponRevoked>();
    Coupon::factory()
        .active()
        .percentage(1000)
        .code("STOP")
        .create()
        .await?;

    let revoked = coupons().await?.revoke(" stop ".into()).await?;
    assert!(revoked.is_expired());
    assert!(!revoked.can_be_applied());
    events.assert_dispatched_where::<CouponRevoked>(|event| event.coupon.code == "STOP");

    let missing = coupons().await?.revoke("nope".into()).await;
    assert_eq!(
        missing.expect_err("missing").to_string(),
        "No coupon found for code [NOPE]."
    );

    let mut row = Coupon::query()
        .filter(Coupon::code.eq("STOP"))
        .first()
        .await?
        .expect("row");
    update!(row {
        expires_at: None::<laravel::time::Timestamp>
    })
    .await?;
    assert!(row.can_be_applied());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn expire_all_revokes_every_live_coupon_or_one_code(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let events = event::fake().only::<CouponRevoked>();
    Coupon::factory().active().percentage(1000).code("ONE").create().await?;
    Coupon::factory().active().percentage(1000).code("TWO").create().await?;
    let mut later = Coupon::factory().percentage(1000).code("LATER").create().await?;
    later.expire(Some(laravel::now().plus(3.days()).timestamp())).await?;
    Coupon::factory()
        .expired()
        .percentage(1000)
        .code("OLD")
        .create()
        .await?;
    let mut gone = Coupon::factory().percentage(1000).code("GONE").create().await?;
    gone.trash().await?;

    assert_eq!(coupons().await?.expire_all(Some(" one ")).await?, 1);
    assert_eq!(coupons().await?.expire_all(Some("missing")).await?, 0);
    assert_eq!(coupons().await?.expire_all(None).await?, 2);
    assert_eq!(coupons().await?.expire_all(None).await?, 0);
    events.assert_dispatched_times::<CouponRevoked>(3);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn prune_soft_deletes_by_default_and_force_purges(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = create!(Customer { name: "Ada" }).await?;
    let mut ancient = Coupon::factory().active().percentage(1000).create().await?;
    ada.redeem_coupon(&ancient, Money::of_minor(1000, "EUR")?).await?;
    ancient.expire(Some(days_ago(40))).await?;
    let mut recent = Coupon::factory().active().percentage(1000).create().await?;
    recent.expire(Some(days_ago(10))).await?;
    Coupon::factory().active().percentage(1000).create().await?;

    let negative = coupons().await?.prune(-1, false).await;
    assert!(matches!(negative, Err(CouponsError::NegativePruneWindow { days: -1 })));
    assert_eq!(coupons().await?.prune(i64::MAX, false).await?, 0);

    assert_eq!(coupons().await?.prune(30, false).await?, 1);
    assert_eq!(Coupon::query().filter(Coupon::only_trashed()).count().await?, 1);
    assert_eq!(CouponRedemption::query().count().await?, 1);

    // A forced prune also purges what the soft prune trashed, with its redemptions.
    assert_eq!(coupons().await?.prune(5, true).await?, 2);
    assert_eq!(Coupon::query().count().await?, 1);
    assert_eq!(CouponRedemption::query().count().await?, 0);
    Ok(())
}

/// A window reaching before 1000-01-01 can't be bound on PostgreSQL or MySQL, and nothing
/// expired that long ago: it prunes nothing.
#[laravel::test(app = common::create)]
async fn a_window_past_the_databases_range_prunes_nothing(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mut old = Coupon::factory().active().percentage(1000).create().await?;
    old.expire(Some(days_ago(40))).await?;

    assert_eq!(coupons().await?.prune(3_000_000, false).await?, 0);
    assert_eq!(coupons().await?.prune(3_000_000, true).await?, 0);
    assert_eq!(Coupon::live().count().await?, 1);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_scopes_match_the_php_twin(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let active = Coupon::factory()
        .active()
        .percentage(1000)
        .code("ACTIVE")
        .create()
        .await?;
    let expired = Coupon::factory().active().expired().percentage(1000).create().await?;
    let full = Coupon::factory()
        .active()
        .percentage(1000)
        .max_usage(1)
        .usage(1)
        .create()
        .await?;
    let inactive = Coupon::factory().percentage(1000).create().await?;

    let ids = async |condition| -> laravel::Result<Vec<i64>> {
        let mut ids: Vec<i64> = Coupon::live()
            .filter(condition)
            .get()
            .await?
            .into_iter()
            .map(|coupon| coupon.id)
            .collect();
        ids.sort_unstable();
        Ok(ids)
    };
    assert_eq!(ids(Coupon::active()).await?, vec![active.id, expired.id, full.id]);
    assert_eq!(ids(Coupon::expired()).await?, vec![expired.id]);
    assert_eq!(ids(Coupon::exhausted()).await?, vec![full.id]);
    assert_eq!(ids(Coupon::redeemable()).await?, vec![active.id]);
    assert_eq!(ids(Coupon::with_code(" active")).await?, vec![active.id]);
    assert_eq!(ids(Coupon::with_code("  ")).await?, Vec::<i64>::new());
    let redeemable: Vec<i64> = coupons()
        .await?
        .redeemable()
        .get()
        .await?
        .iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(redeemable, vec![active.id]);
    assert!(!inactive.can_be_applied());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_expire_command_sweeps_and_refuses_a_blank_code(app: Application) -> laravel::Result<()> {
    Coupon::factory().active().percentage(1000).code("A").create().await?;
    Coupon::factory().active().percentage(1000).code("B").create().await?;

    app.command("coupons:expire --code=")
        .await
        .assert_failed()
        .assert_error_output_contains("The --code option needs a coupon code; omit it to expire every coupon.");
    app.command("coupons:expire --code=a")
        .await
        .assert_successful()
        .assert_error_output_contains("Expired 1 coupon(s).");
    app.command("coupons:expire")
        .await
        .assert_successful()
        .assert_error_output_contains("Expired 1 coupon(s).");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_prune_command_validates_its_window(app: Application) -> laravel::Result<()> {
    let mut old = Coupon::factory().percentage(1000).create().await?;
    old.expire(Some(days_ago(31))).await?;

    app.command("coupons:prune --days=abc")
        .await
        .assert_failed()
        .assert_error_output_contains("The --days option must be a whole number of days, \"abc\" given.");
    app.command("coupons:prune --days=-2")
        .await
        .assert_failed()
        .assert_error_output_contains("The prune window must be zero days or more, -2 given.");
    app.command("coupons:prune")
        .await
        .assert_successful()
        .assert_error_output_contains("Pruned 1 coupon(s).");
    app.command("coupons:prune --days=0 --force")
        .await
        .assert_successful()
        .assert_error_output_contains("Pruned 1 coupon(s).");
    assert_eq!(Coupon::query().count().await?, 0);
    Ok(())
}
