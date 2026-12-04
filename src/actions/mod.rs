//! The use cases: one struct each, with one `execute`. The manager runs them; call them
//! directly to skip the container.

mod check_coupon;
pub(crate) mod create_coupon;
mod expire_coupons;
mod prune_coupons;
mod redeem_coupon;
mod revoke_coupon;

pub use check_coupon::CheckCoupon;
pub use create_coupon::CreateCoupon;
pub use expire_coupons::ExpireCoupons;
pub use prune_coupons::PruneCoupons;
pub use redeem_coupon::RedeemCoupon;
pub use revoke_coupon::RevokeCoupon;

/// Runs `work` in a transaction (a savepoint inside the host's), three attempts on a deadlock or
/// a busy SQLite database.
pub(crate) async fn transaction<T, F>(work: F) -> crate::error::Result<T>
where
    F: AsyncFnOnce() -> crate::error::Result<T> + Clone,
{
    laravel::db::transaction_with_attempts(3, async move |_tx| work().await.map_err(crate::error::framework))
        .await
        .map_err(crate::error::CouponsError::lift)
}
