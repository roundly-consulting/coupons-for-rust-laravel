//! The PHP twin's contract fixtures: the SQLite schema of both tables, and the discount math,
//! usage figures and code normalisation.

mod common;

use coupons_for_rust_laravel::codes::normalize;
use coupons_for_rust_laravel::{Coupon, CouponsError, DiscountType};
use laravel::testing::prelude::*;
use money_for_rust_laravel::{Money, MoneyColumns, MoneyError};
use serde_json::{Value, json};

#[laravel::test(app = common::create)]
async fn the_schema_matches_the_php_twin(app: Application) -> laravel::Result<()> {
    let _ = &app;
    // The golden is the PHP twin's SQLite schema; the PostgreSQL leg checks behaviour only.
    if laravel::db::default_connection()?.driver() != laravel::db::Driver::Sqlite {
        return Ok(());
    }
    testing_for_rust_laravel::schema::assert_matches_golden(
        common::DIR,
        "contract/schema.sqlite.json",
        &["coupons", "coupon_redemptions"],
    )
    .await
}

/// The PHP class basename of the exception an error stands for.
pub fn php_name(error: &CouponsError) -> &'static str {
    match error {
        CouponsError::Money(MoneyError::CurrencyMismatch(_)) | CouponsError::CurrencyMismatch { .. } => {
            "CurrencyMismatch"
        }
        CouponsError::NotFound { .. } => "CouponNotFound",
        CouponsError::Expired { .. } => "CouponExpired",
        CouponsError::AtMaxUsage { .. } => "CouponAtMaxUsage",
        CouponsError::AlreadyRedeemed { .. } => "CouponAlreadyRedeemed",
        CouponsError::MinimumSpendNotMet { .. } => "MinimumSpendNotMet",
        _ => "unexpected",
    }
}

fn outcome<T>(result: Result<T, CouponsError>, ok: impl FnOnce(T) -> Value) -> Value {
    match result {
        Ok(value) => json!({ "ok": ok(value) }),
        Err(error) => json!({ "error": php_name(&error), "message": error.to_string() }),
    }
}

fn money(money: &Money) -> Value {
    json!({ "minor": money.minor(), "currency": money.currency().code() })
}

fn kind(value: &str) -> DiscountType {
    match value {
        "fixed" => DiscountType::Fixed,
        "percentage" => DiscountType::Percentage,
        _ => DiscountType::FreeShipping,
    }
}

fn column(minor: &Value, currency: &str) -> Result<Option<laravel::numeric::Decimal>, MoneyError> {
    match minor.as_str() {
        Some(minor) => Ok(Some(
            MoneyColumns::write("amount", &Money::of_minor(minor, currency)?)?.0,
        )),
        None => Ok(None),
    }
}

// The math is synchronous; the test runs in an application for the currency registry.
#[allow(clippy::unused_async)]
#[laravel::test(app = common::create_bare)]
async fn the_discount_math_matches_the_php_twin(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let golden = testing_for_rust_laravel::goldens::json(common::DIR, "contract/discounts.json");

    let mut rows = Vec::new();
    for case in golden["discounts"].as_array().into_iter().flatten() {
        let given = &case["coupon"];
        let currency = given["currency"].as_str();
        let mut coupon = Coupon::unsaved(
            "CASE",
            kind(given["type"].as_str().unwrap_or_default()),
            given["value"].as_i64().unwrap_or_default(),
        );
        coupon.currency = currency.map(str::to_owned);
        coupon.max_discount = column(&given["max_discount"], currency.unwrap_or("EUR"))?;
        coupon.minimum_spend = column(&given["minimum_spend"], currency.unwrap_or("EUR"))?;
        let price = Money::of_minor(
            case["price"]["minor"].as_str().unwrap_or_default(),
            case["price"]["currency"].as_str().unwrap_or_default(),
        )?;
        rows.push(json!({
            "coupon": given,
            "price": money(&price),
            "discount_for": outcome(coupon.discount_for(&price), |value| money(&value)),
            "apply": outcome(coupon.apply(&price), |value| money(&value)),
            "preview": outcome(coupon.preview_discount(&price), |value| money(&value)),
            "applies_to_currency": coupon.applies_to_currency(&price),
            "meets_minimum_spend": outcome(coupon.meets_minimum_spend(&price), Value::Bool),
            "free_shipping": coupon.is_free_shipping(),
        }));
    }

    let mut usage = Vec::new();
    for case in golden["usage"].as_array().into_iter().flatten() {
        let mut coupon = Coupon::unsaved("USAGE", DiscountType::Percentage, 1000);
        coupon.usage = case["usage"].as_i64().unwrap_or_default();
        coupon.max_usage = case["max_usage"].as_i64().unwrap_or_default();
        usage.push(json!({
            "usage": coupon.usage,
            "max_usage": coupon.max_usage,
            "remaining_usage": coupon.remaining_usage(),
            "usage_percentage": coupon.usage_percentage(),
            "at_maximum_usage": coupon.is_at_maximum_usage(),
            "used_at_least_once": coupon.has_been_used_at_least_once(),
        }));
    }

    let codes: Vec<Value> = golden["codes"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|case| {
            let given = case["given"].as_str().unwrap_or_default();
            json!({ "given": given, "normalized": normalize(given) })
        })
        .collect();

    testing_for_rust_laravel::goldens::assert_json_matches(
        common::DIR,
        "contract/discounts.json",
        &json!({ "discounts": rows, "usage": usage, "codes": codes }),
    );
    Ok(())
}
