//! Settings: defaults, blank values, and typos that stop the boot.

mod common;

use coupons_for_rust_laravel::{CouponsConfig, DEFAULT_CHARSET};

#[laravel::test]
async fn the_test_application_boots_with_the_defaults() {
    let app = common::create();
    app.boot().await.unwrap_or_else(|error| panic!("{error}"));
    let config = app.config().section::<CouponsConfig>().clone();
    assert!(config.run_migrations);
    assert!(config.track_redeemers);
    assert_eq!(config.default_currency(), "USD");
    assert_eq!(config.code_length.get(), 6);
    assert_eq!(config.charset(), DEFAULT_CHARSET);
    assert_eq!(config.describe_codes(), "6 chars from a 36-symbol alphabet");
}

#[laravel::test]
async fn blank_settings_read_as_their_defaults() {
    let app = common::configure_with(&[
        ("COUPONS_KEY_TYPE", " "),
        ("COUPONS_CURRENCY", ""),
        ("COUPONS_CODE_LENGTH", ""),
        ("COUPONS_CODE_CHARSET", " "),
        ("COUPONS_ROUTE_KEY", ""),
        ("COUPONS_TRACK_REDEEMERS", ""),
    ])
    .create();
    app.boot().await.unwrap_or_else(|error| panic!("{error}"));
    let config = app.config().section::<CouponsConfig>().clone();
    assert_eq!(config.default_currency(), "USD");
    assert_eq!(config.charset(), DEFAULT_CHARSET);
    assert_eq!(config.code_length.get(), 6);
    assert!(config.track_redeemers);
}

#[laravel::test]
async fn env_style_values_are_read() {
    let app = common::configure_with(&[
        ("COUPONS_TRACK_REDEEMERS", "off"),
        ("COUPONS_CODE_LENGTH", "64"),
        ("COUPONS_CURRENCY", "eur"),
        ("COUPONS_CODE_CHARSET", "abc"),
    ])
    .create();
    app.boot().await.unwrap_or_else(|error| panic!("{error}"));
    let config = app.config().section::<CouponsConfig>().clone();
    assert!(!config.track_redeemers);
    assert_eq!(config.code_length.get(), 64);
    assert_eq!(config.default_currency(), "EUR");
    assert_eq!(config.describe_codes(), "64 chars from a 3-symbol alphabet");
}

#[laravel::test]
async fn an_unusable_setting_stops_the_boot() {
    let cases = [
        ("COUPONS_KEY_TYPE", "uuid", "coupons.key_type"),
        ("COUPONS_ROUTE_KEY", "id", "bind {coupon:id} on the route instead"),
        ("COUPONS_CURRENCY", "XXQ", "coupons.default_currency"),
        ("COUPONS_CODE_CHARSET", "A", "must contain at least 2 symbols"),
        (
            "COUPONS_CODE_CHARSET",
            "aA",
            "must not contain duplicate symbols (case-insensitively)",
        ),
        (
            "COUPONS_CODE_CHARSET",
            "A B",
            "must not contain whitespace or control characters",
        ),
        (
            "COUPONS_CODE_CHARSET",
            "AB\u{200b}",
            "must not contain whitespace or control characters",
        ),
    ];
    for (key, value, message) in cases {
        let app = common::configure_with(&[(key, value)]).create();
        let error = app.boot().await.expect_err("the boot should fail");
        assert!(error.to_string().contains(message), "{key}={value}: {error}");
        if key == "COUPONS_CODE_CHARSET" {
            // The alphabet is the key space of every generated code: never echoed.
            assert!(!error.to_string().contains(value.trim()), "{error}");
        }
    }
}

#[laravel::test]
async fn an_out_of_range_or_mistyped_setting_refuses_the_app() {
    for (key, value) in [
        ("COUPONS_CODE_LENGTH", "3"),
        ("COUPONS_CODE_LENGTH", "65"),
        ("COUPONS_CODE_LENGTH", "six"),
        ("COUPONS_TRACK_REDEEMERS", "maybe"),
        ("COUPONS_RUN_MIGRATIONS", "sometimes"),
    ] {
        let built = std::panic::catch_unwind(|| common::configure_with(&[(key, value)]).create());
        let refused = match built {
            Err(_) => true,
            Ok(app) => app.boot().await.is_err(),
        };
        assert!(refused, "{key}={value} should be refused");
    }
}

#[test]
fn an_invalid_alphabet_reads_as_invalid_in_the_summary() {
    let mut config = CouponsConfig {
        run_migrations: true,
        key_type: "bigint".into(),
        default_currency: "USD".into(),
        track_redeemers: true,
        code_length: "6".into(),
        code_charset: "A".into(),
        route_key: "code".into(),
    };
    assert_eq!(
        config.describe_codes(),
        "INVALID: Configuration value [coupons.code.charset] must contain at least 2 symbols."
    );
    config.code_charset = "ab".into();
    assert!(config.validate().is_ok());
}

#[test]
fn reading_the_settings_outside_an_application_is_an_error() {
    let error = CouponsConfig::current().expect_err("no application");
    assert!(error.to_string().contains("running application"), "{error}");
}

#[tokio::test]
async fn the_api_outside_an_application_is_an_error_not_a_panic() {
    assert!(coupons_for_rust_laravel::coupons().await.is_err());
    let manager = coupons_for_rust_laravel::CouponsManager;
    for outcome in [
        coupons_for_rust_laravel::CouponsApi::exists(&manager, "SUMMER")
            .await
            .map(|_| ()),
        coupons_for_rust_laravel::CouponsApi::expire_all(&manager, None)
            .await
            .map(|_| ()),
        coupons_for_rust_laravel::CouponsApi::prune(&manager, 30, false)
            .await
            .map(|_| ()),
    ] {
        let error = outcome.expect_err("no application");
        assert!(
            error.to_string().contains("running Laravel Rust application"),
            "{error}"
        );
    }
}

#[test]
fn the_key_type_must_be_the_one_this_build_stores() {
    let mut config = CouponsConfig {
        run_migrations: true,
        key_type: coupons_for_rust_laravel::redeemer_key_type().into(),
        default_currency: "USD".into(),
        track_redeemers: true,
        code_length: "6".into(),
        code_charset: String::new(),
        route_key: "code".into(),
    };
    assert!(config.validate().is_ok());
    let other = if coupons_for_rust_laravel::redeemer_key_type() == "uuid" {
        "ulid"
    } else {
        "uuid"
    };
    config.key_type = other.into();
    let error = config.validate().expect_err("another key type").to_string();
    assert!(error.contains("the type this build stores"), "{error}");
}
