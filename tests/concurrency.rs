//! Concurrent redemptions never pass a cap: the row lock (PostgreSQL, MySQL) or the write lock
//! (SQLite) serialises them, and SQLite's busy refusals are retried.

mod common;

use coupons_for_rust_laravel::{Coupon, CouponRedemption, CouponsError, coupon_code};
use laravel::model::create;
use laravel::testing::prelude::*;
use money_for_rust_laravel::Money;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use common::Customer;

/// A real database the tasks share (no per-test transaction): a file on SQLite, a database of
/// its own on PostgreSQL.
fn create_shared(name: &str) -> Application {
    let url = if common::is_sqlite() {
        let path = std::env::temp_dir().join(format!("coupons-{name}-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&path);
        format!("sqlite://{}?mode=rwc&busy_timeout=5000", path.display())
    } else {
        let url = std::env::var("DATABASE_URL").unwrap_or_default();
        match url.rfind('/') {
            Some(slash) => format!("{}/coupons_{name}", &url[..slash]),
            None => url,
        }
    };
    let connection = std::env::var("DB_CONNECTION").unwrap_or_else(|_| "sqlite".to_owned());
    common::bare(&[("DB_CONNECTION", connection.as_str()), ("DATABASE_URL", url.as_str())])
        .with_migrations(common::fixture_migrations())
        .create()
}

fn create_redemptions() -> Application {
    create_shared("redemptions")
}

fn create_creates() -> Application {
    create_shared("creates")
}

/// One redemption, retried while the database is too busy to take it.
async fn redeem(id: i64, redeemer: ModelRef) -> Result<(), CouponsError> {
    let coupon = Coupon::query()
        .filter(Coupon::id.eq(id))
        .first()
        .await?
        .expect("the coupon");
    let mut attempts = 0;
    loop {
        attempts += 1;
        match coupon_code(&coupon)
            .redeem(Money::of_minor(1000, "EUR")?, Some(redeemer.clone()))
            .await
        {
            Err(CouponsError::Framework(_)) if attempts < 50 => tokio::task::yield_now().await,
            outcome => return outcome.map(|_| ()),
        }
    }
}

#[laravel::test(app = create_redemptions)]
async fn concurrent_redemptions_never_pass_the_caps(app: Application) -> laravel::Result<()> {
    app.command("migrate:fresh --force").await.assert_successful();
    let ada = create!(Customer { name: "Ada" }).await?;
    let lin = create!(Customer { name: "Lin" }).await?;
    let coupon = Coupon::factory()
        .active()
        .percentage(1000)
        .max_usage(5)
        .max_usage_per_redeemer(2)
        .create()
        .await?;

    let mut tasks = Vec::new();
    for round in 0..12 {
        let redeemer = ModelRef::of(if round % 2 == 0 { &ada } else { &lin });
        tasks.push(laravel::task::spawn(redeem(coupon.id, redeemer)));
    }
    let mut redeemed = 0;
    let mut refused = 0;
    for task in tasks {
        match task.await? {
            Ok(()) => redeemed += 1,
            Err(error) if error.is_not_redeemable() => refused += 1,
            Err(error) => return Err(error.into()),
        }
    }

    // Two redeemers with two uses each: four, though the global cap would allow five.
    assert_eq!((redeemed, refused), (4, 8));
    let fresh = Coupon::query()
        .filter(Coupon::id.eq(coupon.id))
        .first()
        .await?
        .expect("the coupon");
    assert_eq!(fresh.usage, 4);
    assert_eq!(CouponRedemption::query().count().await?, 4);
    for redeemer in [&ada, &lin] {
        assert_eq!(fresh.usage_by(&ModelRef::of(redeemer)).await?, 2);
    }
    Ok(())
}

#[laravel::test(app = create_creates)]
async fn concurrent_creates_of_one_code_leave_one_live_coupon(app: Application) -> laravel::Result<()> {
    app.command("migrate:fresh --force").await.assert_successful();
    let mut tasks = Vec::new();
    for _ in 0..6 {
        tasks.push(laravel::task::spawn(async {
            let mut attempts = 0;
            loop {
                attempts += 1;
                let created = coupons_for_rust_laravel::coupons()
                    .await?
                    .create(coupons_for_rust_laravel::data::CreateCoupon::free_shipping().code("RACE"))
                    .await;
                match created {
                    Err(CouponsError::Framework(_)) if attempts < 50 => tokio::task::yield_now().await,
                    outcome => return outcome.map(|_| ()),
                }
            }
        }));
    }
    let mut created = 0;
    for task in tasks {
        match task.await? {
            Ok(()) => created += 1,
            Err(CouponsError::CodeTaken { code }) => assert_eq!(code, "RACE"),
            Err(error) => return Err(error.into()),
        }
    }
    assert_eq!(created, 1);
    assert_eq!(Coupon::query().count().await?, 1);
    Ok(())
}
