//! `{coupon}` route binding (the PHP implicit binding with `Coupon::resolveRouteBindingQuery`).

use laravel::routing::RouteModel;

use crate::models::Coupon;

/// The live coupon a `{coupon}` route segment names. Take it as `Bound<RoutedCoupon>`.
///
/// The segment is a code, matched in its canonical form (` summer ` binds `SUMMER`), among the
/// coupons not pruned: a pruned coupon is a 404, and a code reissued after a prune binds the new
/// coupon. `Bound<Coupon>` binds by the exact stored code and sees pruned rows too: use this
/// instead.
#[derive(Debug, Clone)]
pub struct RoutedCoupon(pub Coupon);

impl RoutedCoupon {
    /// The coupon.
    #[must_use]
    pub fn into_inner(self) -> Coupon {
        self.0
    }
}

impl std::ops::Deref for RoutedCoupon {
    type Target = Coupon;

    fn deref(&self) -> &Coupon {
        &self.0
    }
}

impl RouteModel for RoutedCoupon {
    const PARAMETER: &'static str = "coupon";

    type Key = String;

    async fn find(code: String) -> laravel::Result<Option<Self>> {
        Ok(Coupon::live().filter(Coupon::with_code(&code)).first().await?.map(Self))
    }
}
