use std::fmt;
use std::sync::Arc;

use laravel::model::create;
use laravel::numeric::Decimal;
use money_for_rust_laravel::{Currency, CurrencyMismatch, Money, MoneyColumns, MoneyError};

use crate::codes;
use crate::config::CouponsConfig;
use crate::data;
use crate::error::{CouponsError, Result};
use crate::events::CouponCreated;
use crate::models::Coupon;

/// How many candidates to try before giving up: a collision this persistent means the
/// configured code space is nearly full, and looping on would never end.
pub const MAX_CODE_ATTEMPTS: u32 = 10;

type Picker = Arc<dyn Fn(usize) -> usize + Send + Sync>;

/// Creates and stores a coupon (the PHP `CreateCouponAction`).
#[derive(Clone)]
pub struct CreateCoupon {
    pick: Picker,
}

impl fmt::Debug for CreateCoupon {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("CreateCoupon").finish_non_exhaustive()
    }
}

impl Default for CreateCoupon {
    fn default() -> Self {
        Self::new()
    }
}

impl CreateCoupon {
    /// The action, drawing generated codes from the thread's CSPRNG.
    #[must_use]
    pub fn new() -> Self {
        Self {
            pick: Arc::new(codes::secure_pick),
        }
    }

    /// The action, drawing each generated-code symbol with `pick` (an index below its argument):
    /// for tests that need known codes.
    #[must_use]
    pub fn with_picker(pick: impl Fn(usize) -> usize + Send + Sync + 'static) -> Self {
        Self { pick: Arc::new(pick) }
    }

    /// Creates the coupon; `quiet` skips [`CouponCreated`] (for seeders and fixtures).
    ///
    /// # Errors
    ///
    /// - an invalid definition ([`CouponsError::BlankCode`], [`CouponsError::FixedWithoutCurrency`],
    ///   [`CouponsError::NegativeValue`], [`CouponsError::PercentOutOfRange`],
    ///   [`CouponsError::NegativeMaxDiscount`]);
    /// - a money `CurrencyMismatch` when the minimum spend or cap is in another currency than
    ///   the coupon;
    /// - [`CouponsError::InvalidCharset`] or [`CouponsError::CodeSpaceExhausted`] when a code
    ///   must be generated (a generated code another writer takes before the insert is drawn
    ///   again, up to [`MAX_CODE_ATTEMPTS`] inserts);
    /// - [`CouponsError::CodeTaken`] when a live coupon holds the explicit code (a code only
    ///   pruned coupons hold is free to reuse).
    pub async fn execute(&self, data: data::CreateCoupon, quiet: bool) -> Result<Coupon> {
        let generated = data.code.is_none();
        let mut code = match &data.code {
            None => self.unique_code().await?,
            Some(code) => codes::normalize(code),
        };
        data.assert_valid(&code)?;
        if !generated && Coupon::live().filter(Coupon::with_code(&code)).exists().await? {
            return Err(CouponsError::CodeTaken { code });
        }
        let currency = data.locked_currency();
        let minimum_spend = shared_column("minimum_spend", data.minimum_spend.as_ref(), currency.as_ref())?;
        let max_discount = shared_column("max_discount", data.max_discount.as_ref(), currency.as_ref())?;
        let currency = currency.map(|currency| currency.code().to_owned());
        let mut attempts = 1;
        let coupon = loop {
            let insert = {
                let code = code.clone();
                let (currency, minimum_spend, max_discount) =
                    (currency.clone(), minimum_spend.clone(), max_discount.clone());
                let (kind, value, max_usage) = (data.kind, data.value, data.max_usage);
                async move || {
                    Ok(create!(Coupon {
                        kind: kind,
                        value: value,
                        code: code,
                        max_usage: max_usage,
                        currency: currency,
                        minimum_spend: minimum_spend,
                        max_discount: max_discount,
                    })
                    .await?)
                }
            };
            // A savepoint inside the host's transaction, so a lost race on the code leaves it
            // usable on PostgreSQL; the unique index on live codes is the arbiter.
            match laravel::db::transaction(async move |_| insert().await.map_err(crate::error::framework)).await {
                Ok(coupon) => break coupon,
                // A generated code another writer took after the check: draw another one.
                Err(error) if generated && laravel::db::is_unique_violation(&error) => {
                    if attempts >= MAX_CODE_ATTEMPTS {
                        return Err(CouponsError::CodeSpaceExhausted {
                            attempts: MAX_CODE_ATTEMPTS,
                        });
                    }
                    attempts += 1;
                    code = self.unique_code().await?;
                }
                Err(error) if laravel::db::is_unique_violation(&error) => {
                    return Err(CouponsError::CodeTaken { code });
                }
                Err(error) => return Err(CouponsError::lift(error)),
            }
        };
        if !quiet {
            crate::actions::after_write(CouponCreated { coupon: coupon.clone() }.dispatch()).await;
        }
        Ok(coupon)
    }

    /// A code in the configured format that no coupon holds. Pruned ones count too, though their
    /// codes are free to reuse: a fresh code never collides with a pruned coupon's history.
    async fn unique_code(&self) -> Result<String> {
        let config = CouponsConfig::current()?;
        let symbols = codes::symbols(config.charset())?;
        for _ in 0..MAX_CODE_ATTEMPTS {
            let code = codes::generate(&symbols, config.code_length.get(), self.pick.as_ref());
            if !Coupon::query().filter(Coupon::with_code(&code)).exists().await? {
                return Ok(code);
            }
        }
        Err(CouponsError::CodeSpaceExhausted {
            attempts: MAX_CODE_ATTEMPTS,
        })
    }
}

/// The amount column of a money value that shares the coupon's `currency` column: refused when
/// it is in another currency, as the PHP cast refuses to re-denominate a shared column.
pub(crate) fn shared_column(key: &str, money: Option<&Money>, currency: Option<&Currency>) -> Result<Option<Decimal>> {
    let Some(money) = money else {
        return Ok(None);
    };
    if let Some(currency) = currency
        && currency != money.currency()
    {
        return Err(MoneyError::from(CurrencyMismatch::Column {
            column: "currency".to_owned(),
            stored: currency.code().to_owned(),
            given: money.currency().code().to_owned(),
        })
        .into());
    }
    Ok(Some(MoneyColumns::write(key, money)?.0))
}
