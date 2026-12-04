//! The README's usage example, run as written.

mod common;

use common::Customer;
use coupons_for_rust_laravel::data::CreateCoupon;
use coupons_for_rust_laravel::{HasCoupons, coupon_code, coupons};
use laravel::model::create;
use laravel::testing::prelude::*;
use money_for_rust_laravel::{Money, Percentage};

#[laravel::test(app = common::create)]
async fn the_readme_example_works(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = create!(Customer { name: "Ada" }).await?;

    let mut summer = coupons()
        .await?
        .create(
            CreateCoupon::percentage(&Percentage::of(25)?)?
                .code("summer")
                .max_discount(Money::of_minor(1000, "EUR")?)
                .max_usage(100),
        )
        .await?;
    summer.activate(None).await?;
    assert_eq!(summer.code, "SUMMER");

    let total = Money::of_minor(8000, "EUR")?;
    assert_eq!(coupon_code("SUMMER").check(Some(total.clone()), None).await?, None);
    assert_eq!(
        coupon_code("SUMMER").preview(total.clone()).await?.to_string(),
        "10.00 EUR"
    );

    let result = ada.redeem_coupon(" summer ", total).await?;
    assert_eq!(result.discount.to_string(), "10.00 EUR");
    assert_eq!(result.total.to_string(), "70.00 EUR");
    assert!(ada.has_redeemed("SUMMER").await?);
    Ok(())
}
