//! The PHP twin's wire fixture: a fixed redemption scenario's results, stored rows, reads, event
//! sequence, error messages and vocabulary.

mod common;

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use common::Customer;
use coupons_for_rust_laravel::data::CreateCoupon;
use coupons_for_rust_laravel::{
    Coupon, CouponCreated, CouponExhausted, CouponRedeemed, CouponRedemptionFailed, CouponRevoked, CouponsError,
    DiscountType, HasCoupons, RedemptionFailureReason, coupons,
};
use laravel::event::Event;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use money_for_rust_laravel::{Currency, Money, Percentage};
use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};
use serde_json::{Value, json};

static EVENTS: LazyLock<Mutex<Vec<Value>>> = LazyLock::new(Mutex::default);
static NAMES: LazyLock<Mutex<HashMap<i64, String>>> = LazyLock::new(Mutex::default);

fn record(event: Value) {
    if let Ok(mut events) = EVENTS.lock() {
        events.push(event);
    }
}

fn name(redeemer: Option<&ModelRef>) -> Value {
    let Some(ModelRef {
        id: RefKey::Int(id), ..
    }) = redeemer
    else {
        return Value::Null;
    };
    NAMES
        .lock()
        .ok()
        .and_then(|names| names.get(id).cloned())
        .map_or(Value::Null, Value::String)
}

fn money(money: &Money) -> Value {
    json!({ "minor": money.minor(), "currency": money.currency().code() })
}

fn create_scenario() -> Application {
    common::configure()
        .with_events(|events, _| {
            events.listen(async |event: Event<CouponCreated>| {
                record(json!({ "event": "CouponCreated", "code": event.coupon.code }));
            });
            events.listen(async |event: Event<CouponRedeemed>| {
                let redeemer = event.result.redeemer.as_ref();
                record(json!({
                    "event": "CouponRedeemed",
                    "code": event.coupon.code,
                    "usage": event.coupon.usage,
                    "discount": money(&event.result.discount),
                    "total": money(&event.result.total),
                    "redeemer": redeemer.map(|redeemer| json!({ "type": redeemer.kind, "name": name(Some(redeemer)) })),
                    "free_shipping": event.result.free_shipping,
                }));
            });
            events.listen(async |event: Event<CouponExhausted>| {
                record(json!({ "event": "CouponExhausted", "code": event.coupon.code, "usage": event.coupon.usage }));
            });
            events.listen(async |event: Event<CouponRedemptionFailed>| {
                record(json!({
                    "event": "CouponRedemptionFailed",
                    "code": event.code,
                    "reason": event.reason.as_str(),
                    "redeemer": name(event.redeemer.as_ref()),
                }));
            });
            events.listen(async |event: Event<CouponRevoked>| {
                record(json!({ "event": "CouponRevoked", "code": event.coupon.code }));
            });
        })
        .create()
}

fn php_name(error: &CouponsError) -> &'static str {
    match error {
        CouponsError::CurrencyMismatch { .. } | CouponsError::Money(_) => "CurrencyMismatch",
        CouponsError::NotFound { .. } => "CouponNotFound",
        CouponsError::Expired { .. } => "CouponExpired",
        CouponsError::AtMaxUsage { .. } => "CouponAtMaxUsage",
        CouponsError::AlreadyRedeemed { .. } => "CouponAlreadyRedeemed",
        CouponsError::MinimumSpendNotMet { .. } => "MinimumSpendNotMet",
        _ => "unexpected",
    }
}

fn row(coupon: &Coupon) -> Value {
    json!({
        "code": coupon.code,
        "type": coupon.kind.as_str(),
        "value": coupon.value,
        "usage": coupon.usage,
        "max_usage": coupon.max_usage,
        "max_usage_per_redeemer": coupon.max_usage_per_redeemer,
        "currency": coupon.currency,
        "minimum_spend": coupon.minimum_spend.as_ref().map(ToString::to_string),
        "max_discount": coupon.max_discount.as_ref().map(ToString::to_string),
        "activated": coupon.activated_at.is_some(),
        "expired": coupon.is_expired(),
        "trashed": coupon.trashed(),
    })
}

#[allow(clippy::too_many_lines)]
#[laravel::test(app = create_scenario)]
async fn the_wire_matches_the_php_twin(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let eur = Currency::of("EUR")?;
    let ada = create!(Customer { name: "Ada" }).await?;
    let lin = create!(Customer { name: "Lin" }).await?;
    if let Ok(mut names) = NAMES.lock() {
        names.insert(ada.id, "Ada".to_owned());
        names.insert(lin.id, "Lin".to_owned());
    }
    let api = coupons().await?;

    let mut summer = api
        .create(
            CreateCoupon::percentage(&Percentage::of(25)?)?
                .code(" summer ")
                .max_discount(Money::of_minor(1000, &eur)?)
                .max_usage(3),
        )
        .await?;
    summer.activate(None).await?;
    update!(summer {
        max_usage_per_redeemer: 1_i64
    })
    .await?;

    let mut ten_off = api
        .create(
            CreateCoupon::fixed(&Money::of_minor(1000, &eur)?)?
                .code("TENOFF")
                .minimum_spend(Money::of_minor(5000, &eur)?),
        )
        .await?;
    ten_off.activate(None).await?;

    let mut ship = api
        .create(CreateCoupon::free_shipping().code("SHIPFREE").max_usage(1))
        .await?;
    ship.activate(None).await?;

    let mut quiet = api
        .create_quietly(CreateCoupon::new(DiscountType::Percentage, 1250).code("QUIET"))
        .await?;

    let attempts: [(&str, i64, &str, Option<&Customer>); 13] = [
        ("SUMMER", 2000, "EUR", Some(&ada)),
        ("summer", 8000, "EUR", Some(&ada)),
        ("summer", 8000, "EUR", Some(&lin)),
        ("SUMMER", 8000, "USD", None),
        ("TENOFF", 4999, "EUR", Some(&ada)),
        ("TENOFF", 5000, "EUR", Some(&ada)),
        ("TENOFF", 5000, "EUR", Some(&ada)),
        ("SHIPFREE", 2500, "EUR", Some(&lin)),
        ("SHIPFREE", 2500, "EUR", Some(&lin)),
        ("QUIET", 1000, "EUR", None),
        ("NOPE", 1000, "EUR", Some(&ada)),
        ("SUMMER", 1999, "EUR", None),
        ("SUMMER", 4000, "EUR", None),
    ];
    let mut results = Vec::new();
    for (code, minor, currency, redeemer) in attempts {
        let price = Money::of_minor(minor, currency)?;
        let redeemer = redeemer.map(ModelRef::of);
        let check = api.check(code.into(), Some(price.clone()), redeemer.clone()).await?;
        let result = match api.redeem(code.into(), price.clone(), redeemer.clone()).await {
            Ok(result) => json!({ "ok": {
                "discount": money(&result.discount),
                "total": money(&result.total),
                "free_shipping": result.free_shipping,
                "usage": result.coupon.usage,
            }}),
            Err(error) => json!({ "error": php_name(&error), "message": error.to_string() }),
        };
        results.push(json!({
            "code": code,
            "price": money(&price),
            "redeemer": name(redeemer.as_ref()),
            "check": check.map(RedemptionFailureReason::as_str),
            "result": result,
        }));
    }

    let revoked = api.revoke("tenoff".into()).await?;
    let expired_all = api.expire_all(None).await?;

    let mut redemptions = Vec::new();
    for coupon in [&summer, &ten_off, &ship, &quiet] {
        for redemption in coupon
            .redemptions()
            .order_by(laravel::db::col("id").asc())
            .get()
            .await?
        {
            redemptions.push(json!({
                "coupon": coupon.code,
                "redeemer_type": redemption.redeemer_type,
                "redeemer": name(redemption.redeemer().as_ref()),
                "amount_discounted": redemption.discount()?.minor(),
                "currency": redemption.currency,
            }));
        }
    }

    let mut rows = Vec::new();
    for coupon in [&mut summer, &mut ten_off, &mut ship, &mut quiet] {
        coupon.refresh().await?;
        rows.push(row(coupon));
    }
    let ada_ref = ModelRef::of(&ada);
    let lin_ref = ModelRef::of(&lin);
    let reads = json!({
        "usage_by_ada": summer.usage_by(&ada_ref).await?,
        "remaining_for_ada": summer.remaining_usage_for(&ada_ref).await?,
        "remaining_for_lin": summer.remaining_usage_for(&lin_ref).await?,
        "ada_has_redeemed_summer": ada.has_redeemed(" summer").await?,
        "lin_has_redeemed_tenoff": lin.has_redeemed("TENOFF").await?,
        "remaining_usage": summer.remaining_usage(),
        "usage_percentage": summer.usage_percentage(),
        "revoked": revoked.code,
        "expired_all": expired_all,
        "check_unknown": api.check("missing".into(), None, None).await?.map(RedemptionFailureReason::as_str),
        "check_blank": api.check("  ".into(), None, None).await?.map(RedemptionFailureReason::as_str),
        "check_revoked": api.check("TENOFF".into(), None, None).await?.map(RedemptionFailureReason::as_str),
        "preview_mismatch": money(&api.preview((&summer).into(), Money::of_minor(1000, "USD")?).await?),
    });

    let errors = json!({
        "not_found": CouponsError::NotFound { code: "MISSING".into() }.to_string(),
        "code_taken": CouponsError::CodeTaken { code: "SUMMER".into() }.to_string(),
        "expired": CouponsError::Expired { code: "SUMMER".into() }.to_string(),
        "at_max_usage": CouponsError::AtMaxUsage { code: "SUMMER".into() }.to_string(),
        "already_redeemed": CouponsError::AlreadyRedeemed { code: "SUMMER".into() }.to_string(),
        "currency_mismatch": CouponsError::CurrencyMismatch {
            code: "SUMMER".into(),
            expected: "EUR".into(),
            actual: "USD".into(),
        }
        .to_string(),
        "minimum_spend_not_met": CouponsError::MinimumSpendNotMet {
            code: "TENOFF".into(),
            minimum_spend: Money::of_minor(5000, &eur)?,
        }
        .to_string(),
        "blank_code": CouponsError::BlankCode.to_string(),
        "fixed_without_currency": CouponsError::FixedWithoutCurrency { code: "TENOFF".into() }.to_string(),
        "percent_out_of_range": CouponsError::PercentOutOfRange { basis_points: 10001 }.to_string(),
        "negative_value": CouponsError::NegativeValue { value: -5 }.to_string(),
        "negative_max_discount": CouponsError::NegativeMaxDiscount {
            max_discount: Money::of_minor(-500, "EUR")?,
        }
        .to_string(),
        "invalid_charset": CouponsError::InvalidCharset {
            reason: "must contain at least 2 symbols".into(),
        }
        .to_string(),
        "code_space_exhausted": CouponsError::CodeSpaceExhausted { attempts: 10 }.to_string(),
    });

    let reasons: Vec<Value> = RedemptionFailureReason::ALL
        .into_iter()
        .map(|reason| {
            json!({
                "value": reason.as_str(),
                "key": reason.translation_key(),
                "en": reason.message("SUMMER"),
            })
        })
        .collect();
    let types: Vec<Value> = DiscountType::ALL
        .into_iter()
        .map(|kind| {
            json!({
                "value": kind.as_str(),
                "label": kind.label(),
                "description": kind.description(),
                "requires_value": kind.requires_value(),
            })
        })
        .collect();
    let events = EVENTS.lock().map_or_else(|_| Vec::new(), |events| events.clone());

    testing_for_rust_laravel::goldens::assert_json_matches(
        common::DIR,
        "contract/wire.json",
        &json!({
            "results": results,
            "coupons": rows,
            "redemptions": redemptions,
            "reads": reads,
            "events": events,
            "errors": errors,
            "reasons": reasons,
            "types": types,
        }),
    );
    Ok(())
}
