//! `{coupon}` route binding through `RoutedCoupon`: the code in its canonical form, among the
//! live coupons only (the PHP implicit binding on a `SoftDeletes` model with
//! `resolveRouteBindingQuery`).

mod common;

use coupons_for_rust_laravel::{Coupon, RoutedCoupon, coupons};
use laravel::routing::Bound;
use laravel::testing::prelude::*;

async fn show(Bound(coupon): Bound<RoutedCoupon>) -> String {
    format!("{}:{}", coupon.id, coupon.code)
}

fn with_routes() -> Application {
    common::configure()
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/coupons/{coupon}", show);
            });
        })
        .create()
}

#[laravel::test(app = with_routes)]
async fn binds_the_live_coupon_by_its_canonical_code(app: Application) -> laravel::Result<()> {
    let mut pruned = Coupon::factory()
        .active()
        .percentage(1000)
        .code("SUMMER")
        .create()
        .await?;
    app.get("/coupons/summer")
        .await
        .assert_ok()
        .assert_see(&format!("{}:SUMMER", pruned.id));

    // Pruned: a 404, never the trashed row.
    pruned.expire(None).await?;
    assert_eq!(coupons().await?.prune(0, false).await?, 1);
    app.get("/coupons/SUMMER").await.assert_not_found();

    // Reissued: the new coupon, not the pruned one holding the same code.
    let reissued = Coupon::factory()
        .active()
        .percentage(1000)
        .code("SUMMER")
        .create()
        .await?;
    app.get("/coupons/Summer")
        .await
        .assert_ok()
        .assert_see(&format!("{}:SUMMER", reissued.id));
    app.get("/coupons/nope").await.assert_not_found();
    Ok(())
}
