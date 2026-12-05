# Changelog

All notable changes to `coupons-for-rust-laravel` are documented in this file. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## Unreleased

### Added

- Fixed, percentage (basis points) and free-shipping coupons on the PHP twin's `coupons` and
  `coupon_redemptions` tables, with codes stored trimmed and upper-cased and unique among live
  coupons.
- Redemption in one transaction against the row locked for update, with a relative usage
  increment, global and per-redeemer caps, currency locks, minimum spends and capped discounts,
  using money's `Discount` math (half away from zero).
- `coupons()`, `coupon_code()`, `CouponsManager` and the six actions; `CouponsFake` with the
  PHP fake's in-memory rules and assertions.
- `HasCoupons` for redeemers, the `Redeemable` validation rule, generated codes from a CSPRNG in
  the configured format, the `coupons:expire` and `coupons:prune` commands, and the
  `CouponCreated`, `CouponRedeemed`, `CouponExhausted`, `CouponRedemptionFailed` and
  `CouponRevoked` events.
- English and Slovak messages.
- `RoutedCoupon`: `{coupon}` route binding by the normalised code among live coupons (the PHP
  binding).
- UUID and ULID redeemer keys behind the `uuid-keys` / `ulid-keys` features
  (`COUPONS_KEY_TYPE=uuid|ulid`).

### Changed

- `CouponsConfig::current()` returns a `Result`: an error outside a running application instead of
  a panic.

### Fixed

- A listener failing on `CouponRedeemed`, `CouponExhausted`, `CouponCreated` or `CouponRevoked` is
  reported instead of failing a redemption, creation or revocation that is already stored.
- A prune window reaching before 1000-01-01 prunes nothing instead of failing on PostgreSQL/MySQL.
