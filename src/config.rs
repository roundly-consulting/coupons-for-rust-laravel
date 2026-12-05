//! The package settings (`COUPONS_*`).

use laravel::config::Section;
use money_for_rust_laravel::currencies;
use package_toolkit_for_rust_laravel::config::{ConfigError, Ranged, ensure_one_of};

use crate::codes;
use crate::error::CouponsError;
use crate::keys;

/// The shipped generated-code alphabet.
pub const DEFAULT_CHARSET: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";

/// The package's settings, read from the environment (the PHP twin's `config/coupons.php`, same
/// env names). Hosts may also change them in code with `config.section_mut::<CouponsConfig>()`.
/// Every value is checked when the application boots, so a typo stops the boot instead of
/// quietly falling back; a blank value (`KEY=`) is not set and takes the default.
#[derive(Clone, Debug, Section)]
pub struct CouponsConfig {
    /// Run the package migrations (`COUPONS_RUN_MIGRATIONS`); off when the host copies them.
    #[env("COUPONS_RUN_MIGRATIONS", default = true)]
    pub run_migrations: bool,

    /// The key type of the redeemer columns (`COUPONS_KEY_TYPE`: `bigint`, `uuid` or `ulid`). It
    /// must be the type this build stores: `uuid` and `ulid` need the `uuid-keys` / `ulid-keys`
    /// feature.
    #[env("COUPONS_KEY_TYPE", default = "bigint")]
    pub key_type: String,

    /// The currency the shipped factory locks fixed and capped coupons to when a state names
    /// none (`COUPONS_CURRENCY`). Redemption never assumes a currency.
    #[env("COUPONS_CURRENCY", default = "USD")]
    pub default_currency: String,

    /// Record a `coupon_redemptions` row for every redemption with a redeemer
    /// (`COUPONS_TRACK_REDEEMERS`): it powers the per-redeemer caps. Off, the global cap still
    /// applies and per-redeemer caps are not enforced.
    #[env("COUPONS_TRACK_REDEEMERS", default = true)]
    pub track_redeemers: bool,

    /// How many characters a generated code has (`COUPONS_CODE_LENGTH`, 4–64).
    #[env("COUPONS_CODE_LENGTH", default = "6")]
    pub code_length: Ranged<4, 64>,

    /// The alphabet generated codes are drawn from (`COUPONS_CODE_CHARSET`). Codes are
    /// case-insensitive and stored upper-cased, so the alphabet is upper-cased too; it needs at
    /// least two distinct symbols and no whitespace or control characters. Explicit codes are
    /// never checked against it.
    #[env("COUPONS_CODE_CHARSET", default = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789")]
    pub code_charset: String,

    /// The column `{coupon}` route parameters bind by (`COUPONS_ROUTE_KEY`). Route keys are
    /// compiled into the model in Laravel Rust, so only `code` is accepted; bind `{coupon:id}`
    /// on a route that wants the key.
    #[env("COUPONS_ROUTE_KEY", default = "code")]
    pub route_key: String,
}

impl CouponsConfig {
    /// The settings of the running application.
    ///
    /// # Errors
    ///
    /// [`CouponsError::Framework`] outside a running application (no application context).
    pub fn current() -> Result<Self, CouponsError> {
        if laravel::context::Context::current().is_none() {
            return Err(CouponsError::Framework(laravel::Error::msg(
                "CouponsConfig::current() reads the settings of a running application: call it inside one",
            )));
        }
        Ok(laravel::config().section::<Self>().clone())
    }

    /// The default currency code, upper-cased (as money stores codes), `USD` when blank.
    #[must_use]
    pub fn default_currency(&self) -> String {
        or(&self.default_currency, "USD").to_ascii_uppercase()
    }

    /// The generated-code alphabet, the shipped one when blank.
    #[must_use]
    pub fn charset(&self) -> &str {
        // Not trimmed: whitespace inside a set alphabet is refused, never silently dropped.
        if self.code_charset.trim().is_empty() {
            DEFAULT_CHARSET
        } else {
            &self.code_charset
        }
    }

    /// Checks the settings together, as the PHP twin's strict readers do one by one.
    ///
    /// # Errors
    ///
    /// The first problem: a key type other than the one this build stores, a route key other
    /// than `code`, an unknown default currency, or an unusable alphabet.
    pub fn validate(&self) -> Result<(), CouponsError> {
        let key_type = or(&self.key_type, "bigint").to_ascii_lowercase();
        ensure_one_of("coupons.key_type", &key_type, &["bigint", "uuid", "ulid"])?;
        if key_type != keys::redeemer_key_type() {
            return Err(ConfigError::invalid(
                "coupons.key_type",
                &self.key_type,
                format!(
                    "expected {}, the type this build stores (enable the `uuid-keys` or `ulid-keys` feature for another)",
                    keys::redeemer_key_type()
                ),
            )
            .into());
        }
        if or(&self.route_key, "code") != "code" {
            return Err(ConfigError::invalid(
                "coupons.route_key",
                &self.route_key,
                "expected code (route keys are compiled into the model in Laravel Rust; bind {coupon:id} on the route instead)",
            )
            .into());
        }
        if currencies().find(&self.default_currency()).is_none() {
            return Err(ConfigError::invalid(
                "coupons.default_currency",
                &self.default_currency,
                "expected a registered currency code",
            )
            .into());
        }
        codes::symbols(self.charset())?;
        Ok(())
    }

    /// The `about`-style summary of the generated-code format: the alphabet by size only, since
    /// printing it would hand a brute-forcer the key space.
    #[must_use]
    pub fn describe_codes(&self) -> String {
        match codes::symbols(self.charset()) {
            Ok(symbols) => format!(
                "{} chars from a {}-symbol alphabet",
                self.code_length.get(),
                symbols.len()
            ),
            Err(error) => format!("INVALID: {error}"),
        }
    }
}

/// `value`, or `default` when it is blank (`''` or whitespace: a host's `KEY=`).
fn or<'a>(value: &'a str, default: &'a str) -> &'a str {
    if value.trim().is_empty() { default } else { value.trim() }
}
