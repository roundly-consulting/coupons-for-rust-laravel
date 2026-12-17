<!-- roundly-hero:start -->
<p align="center">
  <a href="https://roundly-consulting.com/open-source/docs/coupons-for-rust-laravel?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=coupons-for-rust-laravel">
    <img src="https://raw.githubusercontent.com/roundly-consulting/coupons-for-rust-laravel/main/art/hero.png" alt="Coupons for Rust Laravel — Roundly open source" width="100%">
  </a>
</p>
<!-- roundly-hero:end -->

<!-- roundly-badges:start -->
<p align="center">
  <a href="https://crates.io/crates/coupons-for-rust-laravel"><img src="https://img.shields.io/crates/v/coupons-for-rust-laravel?style=flat-square&label=release" alt="Latest release"></a>
  <a href="https://docs.rs/coupons-for-rust-laravel"><img src="https://img.shields.io/docsrs/coupons-for-rust-laravel?style=flat-square&label=docs.rs" alt="docs.rs"></a>
  <a href="https://github.com/roundly-consulting/coupons-for-rust-laravel/actions/workflows/run-tests.yml"><img src="https://img.shields.io/github/actions/workflow/status/roundly-consulting/coupons-for-rust-laravel/run-tests.yml?branch=main&style=flat-square&label=tests" alt="Tests"></a>
  <a href="https://github.com/roundly-consulting/coupons-for-rust-laravel/actions/workflows/lint.yml"><img src="https://img.shields.io/github/actions/workflow/status/roundly-consulting/coupons-for-rust-laravel/lint.yml?branch=main&style=flat-square&label=lint" alt="Lint"></a>
  <a href="https://donate.stripe.com/dRmeVe8FX5PF1Qd9pXcEw00"><img src="https://img.shields.io/badge/donate-support%20our%20open%20source-F24E29?style=flat-square&logo=stripe&logoColor=white" alt="Donate"></a>
  <a href="https://www.patreon.com/cw/roundly"><img src="https://img.shields.io/badge/patreon-become%20a%20patron-F96854?style=flat-square&logo=patreon&logoColor=white" alt="Patreon"></a>
  <a href="https://roundly-consulting.com/support-us?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=coupons-for-rust-laravel#crypto"><img src="https://img.shields.io/badge/crypto-BTC%20%C2%B7%20ETH%20%C2%B7%20BNB%20%C2%B7%20SOL-F7931A?style=flat-square&logo=bitcoin&logoColor=white" alt="Crypto"></a>
</p>
<!-- roundly-badges:end -->

# Coupons for Rust Laravel

Discount coupons for Laravel Rust: fixed, percentage and free-shipping codes with row-locked
redemption limits, per-redeemer caps, minimum spends and exact money math. The twin of
`coupons-for-laravel`, sharing its tables and wire formats.

## Installation

Requires Rust 1.99 and Laravel Rust 0.4.

```bash
cargo add coupons-for-rust-laravel
cargo add money-for-rust-laravel
```

Redeemers keyed by UUID or ULID turn on a feature in `Cargo.toml`:

```toml
[dependencies]
coupons-for-rust-laravel = { version = "0.2", features = ["uuid-keys"] }   # or "ulid-keys"
```

The crate's `sqlite`, `postgres` and `mysql` features are for its standalone builds, tests and
docs.rs only: your app's own `laravel-rust` driver feature (`database-postgres`, `database-mysql` or
`database-sqlite`) completes the build. `money-for-rust-laravel` gives you `Money` and its
provider. `ModelRef`, `RefKey` and `async_trait` are re-exported at the crate root
(`coupons_for_rust_laravel::ModelRef`), so the toolkit is no install line.

## Usage

Register the providers and let a model redeem coupons:

```rust
use coupons_for_rust_laravel::{CouponsServiceProvider, HasCoupons, coupon_code, coupons};
use coupons_for_rust_laravel::data::CreateCoupon;
use laravel::Application;
use money_for_rust_laravel::{Money, MoneyServiceProvider, Percentage};

Application::configure().with_providers(|providers| {
    providers.add(MoneyServiceProvider);
    providers.add(CouponsServiceProvider);
});

impl HasCoupons for User {}
```

Create, check and redeem:

```rust
let mut summer = coupons()
    .await?
    .create(
        CreateCoupon::percentage(&Percentage::of(25)?)?
            .code("summer")                          // stored as SUMMER
            .max_discount(Money::of_minor(1000, "EUR")?)
            .max_usage(100),
    )
    .await?;
summer.activate(None).await?;

let total = Money::of_minor(8000, "EUR")?;
coupon_code("SUMMER").check(Some(total.clone()), None).await?; // None: redeemable
coupon_code("SUMMER").preview(total.clone()).await?;           // 10.00 EUR (capped)

let result = ada.redeem_coupon(" summer ", total).await?;      // one use, row-locked
result.discount;                                               // 10.00 EUR
result.total;                                                  // 70.00 EUR
ada.has_redeemed("SUMMER").await?;                             // true
```

<!-- roundly-docs:start -->
## Documentation

The full documentation (configuration, every feature and its API, and testing) lives on our
website: **[roundly-consulting.com/open-source/docs/coupons-for-rust-laravel](https://roundly-consulting.com/open-source/docs/coupons-for-rust-laravel?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=coupons-for-rust-laravel)**

Release notes are in [CHANGELOG.md](CHANGELOG.md). To contribute, see the
[contributing guide](https://github.com/roundly-consulting/.github/blob/main/CONTRIBUTING.md).
<!-- roundly-docs:end -->

<!-- roundly-support:start -->
## Support our work

This crate is free and open source, built and maintained by
[Roundly Consulting](https://roundly-consulting.com/open-source?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=coupons-for-rust-laravel).
If it saves you time, please consider supporting our open-source work — a one-time donation, a
monthly pledge on Patreon or a crypto donation helps fund maintenance, new features and new
packages.

<a href="https://donate.stripe.com/dRmeVe8FX5PF1Qd9pXcEw00"><img src="https://img.shields.io/badge/Donate-Support%20Roundly%20open%20source-F24E29?style=for-the-badge&logo=stripe&logoColor=white" alt="Donate to Roundly open source"></a>
<a href="https://www.patreon.com/cw/roundly"><img src="https://img.shields.io/badge/Patreon-Become%20a%20patron-F96854?style=for-the-badge&logo=patreon&logoColor=white" alt="Become a patron on Patreon"></a>
<a href="https://roundly-consulting.com/support-us?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=coupons-for-rust-laravel#crypto"><img src="https://img.shields.io/badge/Crypto-BTC%20%C2%B7%20ETH%20%C2%B7%20BNB%20%C2%B7%20SOL-F7931A?style=for-the-badge&logo=bitcoin&logoColor=white" alt="Donate crypto: BTC, ETH, BNB or SOL"></a>
<!-- roundly-support:end -->

## License

The MIT License (MIT). See [LICENSE.md](LICENSE.md).
