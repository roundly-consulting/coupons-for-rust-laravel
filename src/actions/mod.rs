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

use std::sync::{Mutex, PoisonError};

use laravel::db::AfterCommitError;

use crate::error::CouponsError;

/// Runs `work` in a transaction (a savepoint inside the host's), three attempts on a deadlock or
/// a busy SQLite database, and returns its value.
///
/// When the commit succeeded but a listener held to it failed (`CouponRedeemed`,
/// `CouponExhausted`), the write is stored: the failure is reported and the committed value
/// returned, so a caller never retries a redemption that already used the coupon.
pub(crate) async fn transaction<T, F>(work: F) -> crate::error::Result<T>
where
    T: Send,
    F: AsyncFnOnce() -> crate::error::Result<T> + Clone + Send,
{
    let slot: Mutex<Option<T>> = Mutex::new(None);
    let kept = &slot;
    // Boxed: laravel-rust 0.3's transaction futures are large (`clippy::large_futures`).
    let outcome = Box::pin(laravel::db::transaction_with_attempts(3, async move |_tx| {
        let value = work().await.map_err(crate::error::framework)?;
        *kept.lock().unwrap_or_else(PoisonError::into_inner) = Some(value);
        Ok(())
    }))
    .await;
    let committed = || slot.lock().unwrap_or_else(PoisonError::into_inner).take();
    match outcome {
        Ok(()) => {
            committed().ok_or_else(|| CouponsError::Framework(laravel::Error::msg("the transaction kept no value")))
        }
        Err(error) if error.is::<AfterCommitError>() => match committed() {
            Some(value) => {
                laravel::report(error);
                Ok(value)
            }
            None => Err(CouponsError::lift(error)),
        },
        Err(error) => Err(CouponsError::lift(error)),
    }
}

/// Fires an event about a write that is already stored. Outside a transaction its listeners run
/// at once, and a failing one is reported rather than returned: the caller must not retry the
/// write (a second coupon with a taken code). Inside a host's transaction it waits for the commit.
pub(crate) async fn after_write(dispatch: impl Future<Output = laravel::Result<()>>) {
    if let Err(error) = dispatch.await {
        laravel::report(error);
    }
}
