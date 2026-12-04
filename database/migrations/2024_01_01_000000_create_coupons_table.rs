//! The coupons. A code is unique among live coupons only: `undeleted_code` mirrors the code
//! while the row is live and is NULL once it is pruned, and a unique index lets NULLs repeat. So
//! a pruned code can be issued again while the old row keeps its code and redemption history.

use laravel::db::AnyTransaction;
use money_for_rust_laravel::{CurrencyColumn, MoneyBlueprint};

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("coupons", |table| {
            table.id();
            table.string("type").default("fixed");
            // Fixed: minor units of `currency`; percentage: basis points. An int, not money.
            table.big_integer("value");
            // Stored trimmed and upper-cased; unique among live rows below.
            table.string("code").index();
            table.integer("usage").default("0");
            table.integer("max_usage").default("0");
            table.integer("max_usage_per_redeemer").unsigned().default("0");
            // The minimum spend and the cap share the coupon's currency column.
            table.currency_code("currency", true);
            table.money("minimum_spend", CurrencyColumn::None, true);
            table.money("max_discount", CurrencyColumn::None, true);
            table.timestamp("activated_at").nullable();
            table.timestamp("expires_at").nullable();
            table.jsonb("meta").nullable();
            table.timestamps();
            table.soft_deletes();
            table
                .string("undeleted_code")
                .nullable()
                .stored_as(laravel::db::raw!("case when deleted_at is null then code end"))
                .unique();
        })
        .await
}
