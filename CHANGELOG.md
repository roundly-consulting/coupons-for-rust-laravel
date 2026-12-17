# Changelog

All notable changes to `coupons-for-rust-laravel` are documented in this file. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## 0.2.0 - 2026-12-17

### Changed

- Builds on Laravel Rust 0.4 (`laravel-rust = "0.4"`), `money-for-rust-laravel` 0.2 and
  `package-toolkit-for-rust-laravel` 0.2.
- **Breaking:** `RedeemerId` (the `ulid-keys` feature) is `laravel::str::Ulid` instead of the
  toolkit's removed `LowerUlid`. Keys are still bound, stored and printed lower case, read all
  upper or all lower case, and a mixed-case spelling is still refused (`UnsupportedKey`).

## 0.1.0 - 2026-12-16

### Added

- `ModelRef`, `RefKey` and `async_trait` are re-exported at the crate root, so the app doesn't
  add the toolkit to name a redeemer.
- CI runs the doctests (`cargo test --doc`), which `llvm-cov` skips.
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

- `coupons()` resolves through the toolkit's `app::resolve`, and every `CouponsManager` method
  that reads the database returns an error outside a running application, never a panic.
- An integer redeemer key given as a string counts only in its canonical spelling: `"5"` is
  redeemer 5, while `"05"`, `"+5"` and `" 5"` are `UnsupportedKey` (they were read as 5).
- `CouponsConfig::current()` returns a `Result`: an error outside a running application instead of
  a panic.
- Builds on Laravel Rust 0.3 (`laravel-rust = "0.3"`); migrations take 0.3's `Transaction`.
- With `ulid-keys`, `RedeemerId` is the toolkit's `LowerUlid`: redeemer keys are bound and stored
  lower case, as PHP's `HasUlids` writes them, so the per-redeemer cap counts the PHP twin's rows on
  PostgreSQL and SQLite. A key given in upper case is the same redeemer; `redeemer()` reads it back
  lower case.

### Fixed

- A listener failing on `CouponRedeemed`, `CouponExhausted`, `CouponCreated` or `CouponRevoked` is
  reported instead of failing a redemption, creation or revocation that is already stored.
- A prune window reaching before 1000-01-01 prunes nothing instead of failing on PostgreSQL/MySQL.
- A refused redemption fires `CouponRedemptionFailed` after its transaction ends, so a listener's
  writes are no longer rolled back (they were, for every reason but an unknown code), and a failing
  listener is reported instead of replacing the refusal error. The PHP twin has the same fix.
- `check()` (and `Coupon::is_redeemable_by`, the handle and the `Redeemable` rule) and the fake's
  `check`/`redeem` refuse a redeemer key the build can't store with `UnsupportedKey` while
  redeemers are tracked, as `redeem()` does, instead of calling it redeemable when the coupon has
  no per-redeemer cap. Rust-only: PHP has no build-time key type.
- A negative `max_discount` is refused at creation (`NegativeMaxDiscount`, real and fake): it was
  stored, and `check()` called the coupon redeemable while every redemption failed with a money
  error. The PHP twin has the same fix (and the new message is in the wire golden).
- `CouponsFake::redeem` returns the coupon with the uses recorded on the fake, this one included
  (it returned the usage before the redemption: `usage` 0 and one use too many left). The PHP twin
  has the same fix.
- A generated code another writer takes between the free-code check and the insert is drawn again
  (up to `MAX_CODE_ATTEMPTS` inserts, then `CodeSpaceExhausted`) instead of failing with
  `CodeTaken` for a code the caller never gave. The PHP twin has the same fix.
- The per-redeemer cap reads the redeemer's rows with a shared lock while redeeming, so inside a
  host's MySQL transaction (REPEATABLE READ) that already read, a redemption committed meanwhile
  is counted instead of missed from the old snapshot (two could pass a cap of one). The PHP twin
  has the same fix.
