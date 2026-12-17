//! Redeemers keyed by UUID or ULID (`COUPONS_KEY_TYPE=uuid|ulid`), built with the `uuid-keys` /
//! `ulid-keys` feature: `cargo test --features sqlite,uuid-keys --test string_keys`. The PHP
//! twin's `UuidRedeemerTest`.

#![cfg(any(feature = "uuid-keys", feature = "ulid-keys"))]

mod common;

use coupons_for_rust_laravel::{Coupon, CouponRedemption, CouponsError, coupon_code, redeemer_key_type};
use laravel::testing::prelude::*;
use money_for_rust_laravel::Money;
use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};

fn keyed() -> Application {
    common::configure_with(&[("COUPONS_KEY_TYPE", redeemer_key_type())]).create()
}

fn key() -> String {
    if redeemer_key_type() == "uuid" {
        "0193b6a2-6f1e-7c3a-9d2b-4c5e6f708192".to_owned()
    } else {
        "01HZY3M5Q8V2N4K6R9T0W1X2Y3".to_owned()
    }
}

#[laravel::test(app = keyed)]
async fn a_string_keyed_redeemer_is_tracked_and_read_back(_app: Application) -> laravel::Result<()> {
    let coupon = Coupon::factory()
        .active()
        .percentage(1000)
        .code("ONCE")
        .max_usage_per_redeemer(1)
        .create()
        .await?;
    let customer = ModelRef {
        kind: "Customer".into(),
        id: RefKey::String(key()),
    };

    coupon_code("ONCE")
        .redeem(Money::of_minor(1000, "EUR")?, Some(customer.clone()))
        .await?;

    let rows = CouponRedemption::of(&customer)?.get().await?;
    assert_eq!(rows.len(), 1);
    // Read back as stored: a UUID as given, a ULID lower case (the upper-case key is the same one).
    let stored = ModelRef {
        kind: "Customer".into(),
        id: RefKey::String(key().to_lowercase()),
    };
    assert_eq!(rows[0].redeemer(), Some(stored));
    assert_eq!(coupon.usage_by(&customer).await?, 1);
    let again = coupon_code("ONCE")
        .redeem(Money::of_minor(1000, "EUR")?, Some(customer))
        .await;
    assert!(matches!(again, Err(CouponsError::AlreadyRedeemed { .. })), "{again:?}");

    let integer = ModelRef {
        kind: "Customer".into(),
        id: RefKey::Int(7),
    };
    let refused = coupon_code("ONCE")
        .redeem(Money::of_minor(1000, "EUR")?, Some(integer))
        .await;
    assert!(matches!(refused, Err(CouponsError::UnsupportedKey(_))), "{refused:?}");
    Ok(())
}

// Q28: a ULID redeemer key is bound and stored lower case, as PHP's `HasUlids` writes it, so the
// rows the PHP twin wrote count towards the per-redeemer cap on PostgreSQL and SQLite; either
// spelling names the same redeemer.
#[cfg(feature = "ulid-keys")]
#[laravel::test(app = keyed)]
async fn ulid_redeemer_keys_are_stored_lower_case(_app: Application) -> laravel::Result<()> {
    let coupon = Coupon::factory()
        .active()
        .percentage(1000)
        .code("LOWER")
        .max_usage_per_redeemer(1)
        .create()
        .await?;
    let upper = ModelRef {
        kind: "Customer".into(),
        id: RefKey::String(key()),
    };
    let lower = ModelRef {
        kind: "Customer".into(),
        id: RefKey::String(key().to_lowercase()),
    };

    coupon_code("LOWER")
        .redeem(Money::of_minor(1000, "EUR")?, Some(upper.clone()))
        .await?;

    let stored: Vec<String> = laravel::db::table("coupon_redemptions")
        .select(["redeemer_id"])
        .pluck("redeemer_id")
        .await?;
    assert_eq!(stored, vec![key().to_lowercase()]);
    assert_eq!(coupon.usage_by(&lower).await?, 1);
    assert_eq!(coupon.usage_by(&upper).await?, 1);
    let again = coupon_code("LOWER")
        .redeem(Money::of_minor(1000, "EUR")?, Some(lower))
        .await;
    assert!(matches!(again, Err(CouponsError::AlreadyRedeemed { .. })), "{again:?}");
    Ok(())
}

// One redeemer never answers to many spellings: a ULID given all upper or all lower case is the
// same key, a mixed-case spelling is refused (laravel-rust 0.4's `Ulid` would read it).
#[cfg(feature = "ulid-keys")]
#[laravel::test(app = keyed)]
async fn mixed_case_ulid_redeemer_keys_are_refused(_app: Application) -> laravel::Result<()> {
    Coupon::factory()
        .active()
        .percentage(1000)
        .code("MIXED")
        .create()
        .await?;
    let mixed = ModelRef {
        kind: "Customer".into(),
        id: RefKey::String("01HZY3M5Q8V2N4K6R9T0W1x2y3".to_owned()),
    };

    let refused = coupon_code("MIXED")
        .redeem(Money::of_minor(1000, "EUR")?, Some(mixed))
        .await;
    assert!(matches!(refused, Err(CouponsError::UnsupportedKey(_))), "{refused:?}");
    Ok(())
}
