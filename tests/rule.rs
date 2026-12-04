//! The `Redeemable` rule and the `HasCoupons` trait against real rows.

mod common;

use common::Customer;
use coupons_for_rust_laravel::{Coupon, HasCoupons, Redeemable};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::validation::{Rule, Rules, ValidationError};
use money_for_rust_laravel::Money;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Value, json};

async fn messages(rule: Redeemable, input: Value) -> Vec<String> {
    let rules = Rules::new().field("code", [Rule::custom(rule)]);
    match rules.validate(input.as_object().expect("object")).await {
        Ok(()) => Vec::new(),
        Err(ValidationError::Invalid(errors)) => {
            let rendered = serde_json::to_value(&errors).unwrap_or_default();
            rendered["code"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|message| message.as_str().map(str::to_owned))
                .collect()
        }
        Err(error) => panic!("{error}"),
    }
}

#[laravel::test(app = common::create)]
async fn the_rule_reports_the_first_failing_reason(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = create!(Customer { name: "Ada" }).await?;
    Coupon::factory()
        .active()
        .percentage(1000)
        .with_minimum_spend(Money::of_minor(5000, "EUR")?)
        .max_usage_per_redeemer(1)
        .code("BIG")
        .create()
        .await?;
    Coupon::factory()
        .active()
        .expired()
        .percentage(1000)
        .code("OLD")
        .create()
        .await?;

    assert_eq!(
        messages(Redeemable::new(), json!({"code": " big "})).await,
        Vec::<String>::new()
    );
    assert_eq!(
        messages(Redeemable::new(), json!({"code": "nope"})).await,
        ["The coupon \"nope\" does not exist."]
    );
    assert_eq!(
        messages(Redeemable::new(), json!({"code": 42})).await,
        ["The coupon \"\" does not exist."]
    );
    assert_eq!(
        messages(Redeemable::new(), json!({"code": "OLD"})).await,
        ["This coupon is no longer available."]
    );
    let small = Redeemable::new().cart_total(Money::of_minor(4999, "EUR")?);
    assert_eq!(
        messages(small, json!({"code": "BIG"})).await,
        ["Your total does not meet this coupon’s minimum spend."]
    );
    let dollars = Redeemable::new().cart_total(Money::of_minor(9000, "USD")?);
    assert_eq!(
        messages(dollars, json!({"code": "BIG"})).await,
        ["This coupon cannot be used in the selected currency."]
    );

    ada.redeem_coupon("BIG", Money::of_minor(6000, "EUR")?).await?;
    let again = Redeemable::new()
        .cart_total(Money::of_minor(6000, "EUR")?)
        .redeemer(ModelRef::of(&ada));
    assert_eq!(
        messages(again, json!({"code": "BIG"})).await,
        ["You have already used this coupon."]
    );
    Ok(())
}

fn create_slovak() -> Application {
    common::configure_with(&[("APP_LOCALE", "sk")]).create()
}

#[laravel::test(app = create_slovak)]
async fn the_rule_speaks_the_current_locale(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let english = "The coupon \"nope\" does not exist.";
    let message = messages(Redeemable::new(), json!({"code": "nope"})).await;
    assert_eq!(message.len(), 1);
    assert_ne!(message[0], english);
    assert!(message[0].contains("nope"));
    Ok(())
}
