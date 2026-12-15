//! The recording test double (the PHP `Coupons::fake()`).

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use laravel::db::{Builder, Condition};
use money_for_rust_laravel::Money;
use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::actions::create_coupon::shared_column;
use crate::codes;
use crate::config::CouponsConfig;
use crate::contract::CouponsApi;
use crate::data::{CouponRef, CreateCoupon, RedemptionResult};
use crate::enums::{DiscountType, RedemptionFailureReason};
use crate::error::{CouponsError, Result};
use crate::guard;
use crate::manager::CouponsManager;
use crate::models::Coupon;

/// One refused redemption the fake recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedRedemption {
    /// The coupon's code.
    pub code: String,
    /// Why it was refused.
    pub reason: RedemptionFailureReason,
}

#[derive(Debug, Default)]
struct State {
    created: Vec<Coupon>,
    redeemed: Vec<RedemptionResult>,
    failed: Vec<FailedRedemption>,
    revoked: Vec<Coupon>,
    expired_all: Vec<Option<String>>,
    pruned: Vec<(i64, bool)>,
    /// Successes per coupon (see [`usage_key`]).
    usage: HashMap<String, i64>,
    /// Tracked successes per coupon and redeemer.
    usage_by_redeemer: HashMap<String, i64>,
}

/// The package's API for host tests. It writes nothing (no row, no event) and records every
/// mutation, including calls made through [`coupon_code`](crate::coupon_code), the coupon model
/// (`redeem_by`) and [`HasCoupons`](crate::HasCoupons), which all go through
/// [`coupons()`](crate::coupons).
///
/// Reads look at the coupons created on the fake first, then at the database. An unknown code
/// is a fresh, unrestricted coupon, so `check()` answers `None` and `redeem()` records a success:
/// check-then-redeem flows work without seeding. A database row gets the real checks. Every
/// recorded success consumes a use, as in production.
///
/// ```ignore
/// let fake = Arc::new(CouponsFake::new());
/// app.swap_as(fake.clone() as Arc<dyn CouponsApi>);
/// // … run the code under test …
/// fake.assert_redeemed(Some("SUMMER"));
/// ```
#[derive(Debug, Default)]
pub struct CouponsFake {
    manager: CouponsManager,
    state: Mutex<State>,
}

impl CouponsFake {
    /// An empty fake.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The coupons created on the fake.
    #[must_use]
    pub fn created(&self) -> Vec<Coupon> {
        self.state().created.clone()
    }

    /// The successful redemptions recorded.
    #[must_use]
    pub fn redeemed(&self) -> Vec<RedemptionResult> {
        self.state().redeemed.clone()
    }

    /// The refused redemptions recorded.
    #[must_use]
    pub fn failed(&self) -> Vec<FailedRedemption> {
        self.state().failed.clone()
    }

    /// The coupons revoked one by one.
    #[must_use]
    pub fn revoked(&self) -> Vec<Coupon> {
        self.state().revoked.clone()
    }

    /// Asserts a coupon was created.
    ///
    /// # Panics
    ///
    /// When none was.
    #[track_caller]
    pub fn assert_created(&self) {
        assert!(
            !self.state().created.is_empty(),
            "Expected a coupon to be created, but none were."
        );
    }

    /// Asserts a coupon `matches` accepts was created.
    ///
    /// # Panics
    ///
    /// When none was.
    #[track_caller]
    pub fn assert_created_matching(&self, matches: impl Fn(&Coupon) -> bool) {
        assert!(
            self.state().created.iter().any(matches),
            "Expected a created coupon matching the callback, but none did."
        );
    }

    /// Asserts no coupon was created.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_nothing_created(&self) {
        assert!(
            self.state().created.is_empty(),
            "Expected no coupons to be created, but some were."
        );
    }

    /// Asserts a coupon was redeemed: any, or the one holding `code`. A refused redemption is
    /// recorded as a failure, never as redeemed.
    ///
    /// # Panics
    ///
    /// When none matches.
    #[track_caller]
    pub fn assert_redeemed(&self, code: Option<&str>) {
        self.assert_redeemed_matching(code, |_| true);
    }

    /// Asserts a redemption (of `code`, when given) that `matches` accepts was recorded.
    ///
    /// # Panics
    ///
    /// When none matches.
    #[track_caller]
    pub fn assert_redeemed_matching(&self, code: Option<&str>, matches: impl Fn(&RedemptionResult) -> bool) {
        let code = code.map(codes::normalize);
        let state = self.state();
        if code.is_none() {
            assert!(
                !state.redeemed.is_empty(),
                "Expected a coupon to be redeemed, but none were."
            );
        }
        assert!(
            state
                .redeemed
                .iter()
                .any(|result| code.as_ref().is_none_or(|code| &result.coupon.code == code) && matches(result)),
            "Expected a matching redemption, but none were recorded."
        );
    }

    /// Asserts the coupon holding `code` was not redeemed.
    ///
    /// # Panics
    ///
    /// When it was.
    #[track_caller]
    pub fn assert_not_redeemed(&self, code: &str) {
        let code = codes::normalize(code);
        assert!(
            !self.state().redeemed.iter().any(|result| result.coupon.code == code),
            "Expected coupon \"{code}\" not to be redeemed, but it was."
        );
    }

    /// Asserts nothing was redeemed.
    ///
    /// # Panics
    ///
    /// When something was.
    #[track_caller]
    pub fn assert_nothing_redeemed(&self) {
        assert!(
            self.state().redeemed.is_empty(),
            "Expected no redemptions, but some were recorded."
        );
    }

    /// Asserts a redemption of `code` was refused: for any reason, or `reason`.
    ///
    /// # Panics
    ///
    /// When none was.
    #[track_caller]
    pub fn assert_redemption_failed(&self, code: &str, reason: Option<RedemptionFailureReason>) {
        let code = codes::normalize(code);
        assert!(
            self.state()
                .failed
                .iter()
                .any(|failed| failed.code == code && reason.is_none_or(|reason| failed.reason == reason)),
            "Expected a failed redemption for coupon \"{code}\", but none were recorded."
        );
    }

    /// Asserts a coupon was revoked: any, or the one holding `code`.
    ///
    /// # Panics
    ///
    /// When none was.
    #[track_caller]
    pub fn assert_revoked(&self, code: Option<&str>) {
        let code = code.map(codes::normalize);
        let revoked = self
            .state()
            .revoked
            .iter()
            .any(|coupon| code.as_ref().is_none_or(|code| &coupon.code == code));
        match code {
            None => assert!(revoked, "Expected a coupon to be revoked, but none were."),
            Some(code) => assert!(revoked, "Expected coupon \"{code}\" to be revoked, but it was not."),
        }
    }

    /// Asserts nothing was revoked: neither one coupon (`revoke`) nor in bulk (`expire_all`).
    ///
    /// # Panics
    ///
    /// When something was.
    #[track_caller]
    pub fn assert_nothing_revoked(&self) {
        let state = self.state();
        assert!(
            state.revoked.is_empty(),
            "Expected no coupons to be revoked, but some were."
        );
        assert!(
            state.expired_all.is_empty(),
            "Expected no coupons to be revoked, but expire_all() was called."
        );
    }

    /// Asserts `expire_all` was called.
    ///
    /// # Panics
    ///
    /// When it was not.
    #[track_caller]
    pub fn assert_expired_all(&self) {
        assert!(
            !self.state().expired_all.is_empty(),
            "Expected expire_all() to be called, but it was not."
        );
    }

    /// Asserts a prune was recorded: any, or one with the given window and/or mode.
    ///
    /// # Panics
    ///
    /// When none matches.
    #[track_caller]
    pub fn assert_pruned(&self, days: Option<i64>, force: Option<bool>) {
        assert!(
            self.state().pruned.iter().any(|&(pruned_days, pruned_force)| {
                days.is_none_or(|days| days == pruned_days) && force.is_none_or(|force| force == pruned_force)
            }),
            "Expected a matching prune, but none were recorded."
        );
    }

    /// Asserts no prune was recorded.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_nothing_pruned(&self) {
        assert!(
            self.state().pruned.is_empty(),
            "Expected no prune, but one was recorded."
        );
    }

    /// The coupon created on the fake that holds `code`, the latest first.
    fn created_here(&self, code: &str) -> Option<Coupon> {
        let code = codes::normalize(code);
        self.state()
            .created
            .iter()
            .rev()
            .find(|coupon| coupon.code == code)
            .cloned()
    }

    /// A known coupon (the row given, one created on the fake, or a live row) or a fresh,
    /// unrestricted, zero-value coupon holding the code.
    async fn resolve_or_make(&self, coupon: CouponRef) -> Result<Coupon> {
        match coupon {
            CouponRef::Model(coupon) => Ok(*coupon),
            CouponRef::Code(code) => Ok(match self.find(&code).await? {
                Some(coupon) => coupon,
                None => Coupon::unsaved(codes::normalize(&code), DiscountType::Percentage, 0),
            }),
        }
    }

    /// The reason the fake reports, judged on a copy whose usage includes the successes recorded
    /// here. It waives "inactive" only for an in-memory coupon with neither an activation nor an
    /// expiry date, by judging it as activated now; a database row gets the real check.
    async fn failure_for(
        &self,
        coupon: &Coupon,
        price: Option<&Money>,
        redeemer: Option<&ModelRef>,
    ) -> Result<Option<RedemptionFailureReason>> {
        let mut judged = coupon.clone();
        judged.usage = coupon.usage + self.state().usage.get(&usage_key(coupon)).copied().unwrap_or(0);
        if !coupon.exists() && coupon.activated_at.is_none() && coupon.expires_at.is_none() {
            judged.activated_at = Some(laravel::now().timestamp());
        }
        // The per-redeemer cap is the guard's last check: judged here, where the redemptions
        // recorded on the fake count with the rows.
        let reason = guard::static_failure(&judged, price)?;
        let Some(redeemer) = redeemer else {
            return Ok(reason);
        };
        if reason.is_some() {
            return Ok(reason);
        }
        Ok(self
            .is_at_redeemer_cap(coupon, redeemer)
            .await?
            .then_some(RedemptionFailureReason::AlreadyRedeemed))
    }

    async fn is_at_redeemer_cap(&self, coupon: &Coupon, redeemer: &ModelRef) -> Result<bool> {
        if coupon.max_usage_per_redeemer <= 0 || !CouponsConfig::current()?.track_redeemers {
            return Ok(false);
        }
        let rows = if coupon.exists() {
            coupon.usage_by(redeemer).await?
        } else {
            0
        };
        let recorded = self
            .state()
            .usage_by_redeemer
            .get(&redeemer_key(coupon, redeemer))
            .copied()
            .unwrap_or(0);
        Ok(rows + recorded >= coupon.max_usage_per_redeemer)
    }

    /// Expires the in-memory coupon holding `code` on the fake too (PHP shares the object).
    fn expire_created(state: &mut State, code: &str, at: laravel::time::Timestamp) {
        if let Some(created) = state.created.iter_mut().rev().find(|coupon| coupon.code == code) {
            created.expires_at = Some(at);
        }
    }
}

#[async_trait]
impl CouponsApi for CouponsFake {
    /// Builds the coupon in memory (nothing is saved), refusing what the real create refuses,
    /// and an explicit code a coupon created on the fake or a live row holds.
    async fn create(&self, data: CreateCoupon) -> Result<Coupon> {
        let code = match &data.code {
            None => format!("FAKE-{}", self.state().created.len() + 1),
            Some(code) => codes::normalize(code),
        };
        data.assert_valid(&code)?;
        if data.code.is_some() && (self.created_here(&code).is_some() || self.manager.exists(&code).await?) {
            return Err(CouponsError::CodeTaken { code });
        }
        let currency = data.locked_currency();
        let mut coupon = Coupon::unsaved(code, data.kind, data.value);
        coupon.max_usage = data.max_usage;
        coupon.minimum_spend = shared_column("minimum_spend", data.minimum_spend.as_ref(), currency.as_ref())?;
        coupon.max_discount = shared_column("max_discount", data.max_discount.as_ref(), currency.as_ref())?;
        coupon.currency = currency.map(|currency| currency.code().to_owned());
        self.state().created.push(coupon.clone());
        Ok(coupon)
    }

    async fn create_quietly(&self, data: CreateCoupon) -> Result<Coupon> {
        self.create(data).await
    }

    async fn find(&self, code: &str) -> Result<Option<Coupon>> {
        match self.created_here(code) {
            Some(coupon) => Ok(Some(coupon)),
            None => self.manager.find(code).await,
        }
    }

    async fn exists(&self, code: &str) -> Result<bool> {
        Ok(self.find(code).await?.is_some())
    }

    /// A query that never matches: the coupons created on the fake have no rows.
    fn redeemable(&self) -> Builder<Coupon> {
        Coupon::query().filter(laravel::db::any(Vec::<Condition>::new()))
    }

    async fn check(
        &self,
        coupon: CouponRef,
        price: Option<Money>,
        redeemer: Option<ModelRef>,
    ) -> Result<Option<RedemptionFailureReason>> {
        guard::assert_redeemer(redeemer.as_ref())?;
        let coupon = self.resolve_or_make(coupon).await?;
        self.failure_for(&coupon, price.as_ref(), redeemer.as_ref()).await
    }

    async fn preview(&self, coupon: CouponRef, price: Money) -> Result<Money> {
        self.resolve_or_make(coupon).await?.preview_discount(&price)
    }

    /// Records a success or, when the coupon would be refused, a failure; never refuses with an
    /// error (but a redeemer key the build can't store is `UnsupportedKey`, as for real). A
    /// success carries the real discount and total and consumes a use; a refusal carries a zero
    /// discount and the full price. The coupon counts the uses recorded here, this one included.
    async fn redeem(&self, coupon: CouponRef, price: Money, redeemer: Option<ModelRef>) -> Result<RedemptionResult> {
        guard::assert_redeemer(redeemer.as_ref())?;
        let coupon = self.resolve_or_make(coupon).await?;
        let reason = self.failure_for(&coupon, Some(&price), redeemer.as_ref()).await?;
        let discount = match reason {
            None => coupon.discount_for(&price)?,
            Some(_) => Money::zero(price.currency())?,
        };
        let mut result = RedemptionResult {
            total: price.subtract(&discount)?,
            discount,
            free_shipping: coupon.is_free_shipping(),
            redeemer: redeemer.clone(),
            coupon,
        };
        let track = CouponsConfig::current()?.track_redeemers;
        let mut state = self.state();
        let key = usage_key(&result.coupon);
        if let Some(reason) = reason {
            result.coupon.usage += state.usage.get(&key).copied().unwrap_or(0);
            state.failed.push(FailedRedemption {
                code: result.coupon.code.clone(),
                reason,
            });
            return Ok(result);
        }
        // The coupon as it stands after this use, as the real redemption returns it.
        let used = state.usage.entry(key).or_default();
        *used += 1;
        result.coupon.usage += *used;
        state.redeemed.push(result.clone());
        if track && let Some(redeemer) = &redeemer {
            *state
                .usage_by_redeemer
                .entry(redeemer_key(&result.coupon, redeemer))
                .or_default() += 1;
        }
        Ok(result)
    }

    /// Expires the coupon in memory (nothing is saved) and records it.
    async fn revoke(&self, coupon: CouponRef) -> Result<Coupon> {
        let mut coupon = self.resolve_or_make(coupon).await?;
        let now = laravel::now().timestamp();
        coupon.expires_at = Some(now);
        let mut state = self.state();
        if !coupon.exists() {
            Self::expire_created(&mut state, &coupon.code, now);
        }
        state.revoked.push(coupon.clone());
        Ok(coupon)
    }

    /// Records the sweep and expires the matching live coupons created on the fake.
    async fn expire_all(&self, code: Option<&str>) -> Result<u64> {
        let mut state = self.state();
        state.expired_all.push(code.map(str::to_owned));
        let code = code.map(codes::normalize);
        let now = laravel::now().timestamp();
        let mut count = 0;
        for coupon in &mut state.created {
            if code.as_ref().is_none_or(|code| &coupon.code == code) && !coupon.is_expired() {
                coupon.expires_at = Some(now);
                count += 1;
            }
        }
        Ok(count)
    }

    /// Records the prune and deletes nothing.
    async fn prune(&self, days: i64, force: bool) -> Result<u64> {
        self.state().pruned.push((days, force));
        Ok(0)
    }
}

/// A row by its key, an in-memory coupon by its code, so a row redeemed by code and by model is
/// one coupon.
fn usage_key(coupon: &Coupon) -> String {
    if coupon.exists() {
        format!("row:{}", coupon.id)
    } else {
        format!("code:{}", coupon.code)
    }
}

fn redeemer_key(coupon: &Coupon, redeemer: &ModelRef) -> String {
    format!("{}|{}|{}", usage_key(coupon), redeemer.kind, redeemer.id)
}
