use laravel::stream::TryStreamExt;
use laravel::time::{Span, Timestamp};

use crate::error::{CouponsError, Result};
use crate::models::Coupon;

/// Deletes coupons that expired more than a number of days ago (the PHP `PruneCouponsAction`).
#[derive(Debug, Clone, Copy, Default)]
pub struct PruneCoupons;

impl PruneCoupons {
    /// The action.
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    /// Soft-deletes by default. `force` deletes for good (with the redemptions), including
    /// coupons an earlier soft prune trashed. Returns how many coupons were pruned.
    ///
    /// # Errors
    ///
    /// [`CouponsError::NegativePruneWindow`] for a negative `days`: the window would reach into
    /// the future and delete live coupons. A database error.
    pub async fn execute(&self, days: i64, force: bool) -> Result<u64> {
        if days < 0 {
            return Err(CouponsError::NegativePruneWindow { days });
        }
        let Some(cutoff) = cutoff(days) else {
            // Before the earliest storable date: nothing expired that long ago.
            return Ok(0);
        };
        let query = if force { Coupon::query() } else { Coupon::live() };
        let mut pages = query
            .filter(Coupon::expires_at.is_not_null() & Coupon::expires_at.le(Some(cutoff)))
            .chunk_by_id(100);
        let mut pruned = 0;
        while let Some(coupons) = pages.try_next().await? {
            for mut coupon in coupons {
                if force {
                    coupon.force_delete().await?;
                } else {
                    coupon.trash().await?;
                }
                pruned += 1;
            }
        }
        Ok(pruned)
    }
}

/// `days` calendar days before now, `None` when that is before 1000-01-01: MySQL's earliest
/// date, which PostgreSQL and MySQL refuse to bind below. Nothing expired that long ago.
fn cutoff(days: i64) -> Option<Timestamp> {
    let span = Span::new().try_days(days).ok()?;
    laravel::now()
        .checked_sub(span)
        .ok()
        .map(|at| at.timestamp())
        .filter(|at| *at >= earliest())
}

/// `1000-01-01T00:00:00Z`.
fn earliest() -> Timestamp {
    Timestamp::from_second(-30_610_224_000).unwrap_or(Timestamp::MIN)
}
