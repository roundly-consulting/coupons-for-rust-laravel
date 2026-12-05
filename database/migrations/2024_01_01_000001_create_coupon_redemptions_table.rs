//! One row per tracked redemption: who redeemed which coupon, and what it took off.

use laravel::db::AnyTransaction;
use money_for_rust_laravel::{CurrencyColumn, MoneyBlueprint};

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("coupon_redemptions", |table| {
            table.id();
            table.foreign_id("coupon_id").constrained().cascade_on_delete();
            // `COUPONS_KEY_TYPE`: the crate's `uuid-keys` / `ulid-keys` feature picks the column.
            #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
            table.nullable_morphs("redeemer");
            #[cfg(feature = "uuid-keys")]
            table.nullable_uuid_morphs("redeemer");
            #[cfg(feature = "ulid-keys")]
            table.nullable_ulid_morphs("redeemer");
            // The PHP macro puts the currency after the amount.
            table.money("amount_discounted", CurrencyColumn::None, false);
            table.currency_code("currency", false);
            table.timestamps();
            table.soft_deletes();
        })
        .await
}
