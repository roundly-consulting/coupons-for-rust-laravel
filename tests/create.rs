//! Creating coupons: definitions, generated codes, code uniqueness among live coupons.

mod common;

use common::Customer;
use coupons_for_rust_laravel::actions::CreateCoupon as Create;
use coupons_for_rust_laravel::data::CreateCoupon;
use coupons_for_rust_laravel::{
    Coupon, CouponCreated, CouponRedemption, CouponsError, DiscountType, HasCoupons, coupons,
};
use laravel::event;
use laravel::model::create;
use laravel::testing::prelude::*;
use money_for_rust_laravel::{Currency, Money, MoneyError, Percentage};
use package_toolkit_for_rust_laravel::reference::ModelRef;

fn eur(minor: i64) -> Money {
    Money::of_minor(minor, "EUR").expect("money")
}

#[laravel::test(app = common::create)]
async fn a_coupon_is_created_normalised_locked_and_announced(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let events = event::fake().only::<CouponCreated>();
    let api = coupons().await?;

    let coupon = api
        .create(
            CreateCoupon::percentage(&Percentage::of("12.5")?)?
                .code("  spring\u{a0}")
                .minimum_spend(eur(2000))
                .max_discount(eur(500))
                .max_usage(10),
        )
        .await?;

    assert_eq!(coupon.code, "SPRING");
    assert_eq!(coupon.kind, DiscountType::Percentage);
    assert_eq!(coupon.value, 1250);
    assert_eq!(coupon.currency.as_deref(), Some("EUR"));
    assert_eq!(coupon.minimum_spend_money()?, Some(eur(2000)));
    assert_eq!(coupon.max_discount_money()?, Some(eur(500)));
    assert_eq!(coupon.max_usage, 10);
    assert!(!coupon.is_active());
    assert!(api.exists("spring").await?);
    assert_eq!(api.find_or_fail(" Spring ").await?.id, coupon.id);
    events.assert_dispatched_where::<CouponCreated>(|event| event.coupon.code == "SPRING");

    api.create_quietly(CreateCoupon::free_shipping().code("QUIET")).await?;
    events.assert_dispatched_times::<CouponCreated>(1);

    let generated = api
        .generate(DiscountType::Fixed, 500, None, 3, Some(Currency::of("USD")?))
        .await?;
    assert_eq!(generated.code.chars().count(), 6);
    assert_eq!(generated.currency.as_deref(), Some("USD"));
    assert_eq!(generated.max_usage, 3);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn invalid_definitions_are_refused(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let api = coupons().await?;

    let blank = api.create(CreateCoupon::free_shipping().code(" \u{200b} ")).await;
    assert!(matches!(blank, Err(CouponsError::BlankCode)));

    let unlocked = api
        .create(CreateCoupon::new(DiscountType::Fixed, 500).code("FIX"))
        .await;
    assert_eq!(
        unlocked.expect_err("refused").to_string(),
        "Fixed coupon [FIX] must be locked to a currency: its value is an amount of minor units of that currency."
    );

    let negative = api
        .create(CreateCoupon::new(DiscountType::Fixed, -5).currency(Currency::of("EUR")?))
        .await;
    assert!(matches!(negative, Err(CouponsError::NegativeValue { value: -5 })));

    // A negative cap would pass `check()` and then fail every redemption.
    let negative_cap = api
        .create(CreateCoupon::percentage(&Percentage::of(10)?)?.max_discount(eur(-500)))
        .await;
    assert_eq!(
        negative_cap.expect_err("refused").to_string(),
        "A coupon's maximum discount cannot be negative, -5.00 EUR given."
    );
    let fake = coupons_for_rust_laravel::CouponsFake::new();
    let faked = coupons_for_rust_laravel::CouponsApi::create(
        &fake,
        CreateCoupon::percentage(&Percentage::of(10)?)?.max_discount(eur(-1)),
    )
    .await;
    assert!(
        matches!(faked, Err(CouponsError::NegativeMaxDiscount { .. })),
        "{faked:?}"
    );

    for basis_points in [-1, 10_001] {
        let out_of_range = api
            .create(CreateCoupon::new(DiscountType::Percentage, basis_points))
            .await;
        assert!(matches!(out_of_range, Err(CouponsError::PercentOutOfRange { .. })));
    }

    let mixed = api
        .create(
            CreateCoupon::percentage(&Percentage::of(10)?)?
                .minimum_spend(eur(1000))
                .max_discount(Money::of_minor(500, "USD")?),
        )
        .await;
    assert!(matches!(
        mixed,
        Err(CouponsError::Money(MoneyError::CurrencyMismatch(_)))
    ));
    assert!(CreateCoupon::percentage(&Percentage::of("12.345")?).is_err());
    assert_eq!(Coupon::query().count().await?, 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_live_code_is_taken_and_a_pruned_one_is_free_again(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let api = coupons().await?;
    let ada = create!(Customer { name: "Ada" }).await?;
    let old = Coupon::factory()
        .active()
        .fixed(100, Some("EUR"))
        .code("XMAS")
        .create()
        .await?;
    ada.redeem_coupon("XMAS", eur(1000)).await?;

    let taken = api.create(CreateCoupon::free_shipping().code(" xmas ")).await;
    assert_eq!(
        taken.expect_err("taken").to_string(),
        "Coupon code [XMAS] is already taken."
    );

    let mut stored = Coupon::query()
        .filter(Coupon::id.eq(old.id))
        .first()
        .await?
        .expect("row");
    stored.trash().await?;
    assert!(api.find("XMAS").await?.is_none());

    let fresh = api
        .generate(DiscountType::Percentage, 1000, Some("XMAS"), 0, None)
        .await?;
    assert_eq!(api.find("XMAS").await?.map(|coupon| coupon.id), Some(fresh.id));
    assert_eq!(Coupon::query().filter(Coupon::code.eq("XMAS")).count().await?, 2);
    assert_eq!(old.redemptions().count().await?, 1);
    assert_eq!(fresh.redemptions().count().await?, 0);
    assert!(!ada.has_redeemed("XMAS").await?);

    // The database refuses a second live holder, and restoring over a live one.
    // Each in a savepoint: PostgreSQL aborts the test's transaction on a failed statement.
    let duplicate = laravel::db::transaction(async |_| Coupon::factory().code("XMAS").create().await).await;
    assert!(duplicate.is_err_and(|error| laravel::db::is_unique_violation(&error)));
    let restored = laravel::db::transaction(async move |_| {
        stored.restore().await.map_err(|error| match error {
            CouponsError::Framework(inner) => inner,
            other => other.into(),
        })
    })
    .await;
    assert!(restored.is_err_and(|error| laravel::db::is_unique_violation(&error)));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn generated_codes_follow_the_configured_format(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let picks = std::sync::atomic::AtomicUsize::new(0);
    let counting = Create::with_picker(move |bound| picks.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % bound);

    let first = counting.execute(CreateCoupon::free_shipping(), true).await?;
    assert_eq!(first.code, "ABCDEF");

    let fixed = Create::with_picker(|_| 0);
    let aaaaaa = fixed.execute(CreateCoupon::free_shipping(), true).await?;
    assert_eq!(aaaaaa.code, "AAAAAA");
    let mut trashed = aaaaaa.clone();
    trashed.trash().await?;
    // A pruned coupon's code still counts as taken for a generated code.
    let exhausted = fixed.execute(CreateCoupon::free_shipping(), true).await;
    assert_eq!(
        exhausted.expect_err("exhausted").to_string(),
        "Could not generate a unique coupon code in 10 attempts: the code space set by [coupons.code.length] and [coupons.code.charset] is nearly exhausted. Widen it, or pass an explicit code."
    );

    let random = coupons().await?.create(CreateCoupon::free_shipping()).await?;
    assert!(
        random
            .code
            .chars()
            .all(|symbol| coupons_for_rust_laravel::DEFAULT_CHARSET.contains(symbol))
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_generated_code_that_loses_the_insert_race_is_drawn_again(app: Application) -> laravel::Result<()> {
    let _ = &app;
    if !common::is_sqlite() {
        return Ok(()); // the race is staged with a SQLite trigger
    }
    // Another writer takes the first candidate between the free-code check and the insert.
    laravel::db::default_connection()?
        .query(laravel::db::sqlx::AssertSqlSafe(
            "CREATE TRIGGER take_the_code BEFORE INSERT ON coupons WHEN NEW.code = 'AAAAAA' \
             BEGIN INSERT INTO coupons (code, value) VALUES ('AAAAAA', 0); END"
                .to_owned(),
        ))
        .unprepared()
        .await?;
    let picks = std::sync::atomic::AtomicUsize::new(0);
    // The first candidate is AAAAAA, every later one BBBBBB.
    let picker =
        Create::with_picker(move |_| usize::from(picks.fetch_add(1, std::sync::atomic::Ordering::Relaxed) >= 6));

    let coupon = picker.execute(CreateCoupon::free_shipping(), true).await?;

    assert_eq!(coupon.code, "BBBBBB");

    // A writer that wins every race: the attempts are bounded.
    laravel::db::default_connection()?
        .query(laravel::db::sqlx::AssertSqlSafe(
            "CREATE TRIGGER take_every_code BEFORE INSERT ON coupons WHEN NEW.value = 1 \
             BEGIN INSERT INTO coupons (code, value) VALUES (NEW.code, 0); END"
                .to_owned(),
        ))
        .unprepared()
        .await?;
    let lost = Create::new()
        .execute(CreateCoupon::new(DiscountType::Percentage, 1), true)
        .await;
    assert!(
        matches!(lost, Err(CouponsError::CodeSpaceExhausted { attempts: 10 })),
        "{lost:?}"
    );
    assert_eq!(Coupon::query().count().await?, 1);
    Ok(())
}

fn create_custom_format() -> Application {
    common::configure_with(&[("COUPONS_CODE_LENGTH", "8"), ("COUPONS_CODE_CHARSET", "äöü")]).create()
}

#[laravel::test(app = create_custom_format)]
async fn a_multibyte_alphabet_is_drawn_by_symbol_and_upper_cased(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let coupon = coupons().await?.create(CreateCoupon::free_shipping()).await?;
    assert_eq!(coupon.code.chars().count(), 8);
    assert!(
        coupon.code.chars().all(|symbol| "ÄÖÜ".contains(symbol)),
        "{}",
        coupon.code
    );

    // Explicit codes ignore the format.
    let explicit = coupons().await?.create(CreateCoupon::free_shipping().code("x")).await?;
    assert_eq!(explicit.code, "X");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn factories_build_the_php_states(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let any = Coupon::factory().create().await?;
    assert!(any.code.len() == 6 && !any.is_active());
    if any.kind == DiscountType::Fixed {
        assert_eq!(any.currency.as_deref(), Some("USD"));
    }
    let capped = Coupon::factory().capped_percentage(2500, None).create().await?;
    assert_eq!(capped.max_discount_money()?, Some(Money::of_minor(500, "USD")?));
    let local = Coupon::factory().for_currency("eur").create().await?;
    assert_eq!(local.currency.as_deref(), Some("EUR"));
    let ada = create!(Customer { name: "Ada" }).await?;
    let row = CouponRedemption::factory()
        .for_coupon(&any)
        .by(&ModelRef::of(&ada))
        .create()
        .await?;
    assert_eq!(row.redeemer(), Some(ModelRef::of(&ada)));
    assert_eq!(row.discount()?.currency().code(), "EUR");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_model_helpers_read_and_write_their_columns(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mut coupon = Coupon::factory()
        .active()
        .percentage(2000)
        .code("HELP")
        .create()
        .await?;
    coupon.set_max_usage_to(4).await?;
    assert_eq!(coupon.max_usage, 4);
    assert_eq!(coupon.remaining_usage(), Some(4));
    assert!(!coupon.has_been_used_at_least_once());
    let discount = coupon.discount(&Currency::of("EUR")?)?;
    assert_eq!(discount.label(), Some("HELP"));

    let guest_row = CouponRedemption::factory().for_coupon(&coupon).create().await?;
    assert_eq!(guest_row.redeemer(), None);
    let stringly = ModelRef {
        kind: "Guest".into(),
        id: package_toolkit_for_rust_laravel::reference::RefKey::String("x".into()),
    };
    assert!(matches!(
        CouponRedemption::of(&stringly),
        Err(CouponsError::UnsupportedKey(_))
    ));
    assert!(coupon.usage_by(&stringly).await.is_err());

    let mut unlocked = Coupon::unsaved("RAW", DiscountType::Fixed, 100);
    assert!(matches!(
        unlocked.discount_for(&eur(1000)),
        Err(CouponsError::FixedWithoutCurrency { .. })
    ));
    unlocked.kind = DiscountType::FreeShipping;
    assert_eq!(unlocked.discount_for(&eur(1000))?, eur(0));
    coupon.force_delete().await?;
    assert_eq!(CouponRedemption::query().count().await?, 0);
    Ok(())
}
