//! The key type of the redeemer columns (the PHP twin's `coupons.key_type`), chosen at build time
//! because a model's field types can't follow runtime config.

use package_toolkit_for_rust_laravel::reference::RefKey;

#[cfg(all(feature = "ulid-keys", feature = "uuid-keys"))]
compile_error!("enable one of the `ulid-keys` and `uuid-keys` features, not both");

/// The key of a redeemer as the `redeemer_id` column stores it: an integer, or a ULID / UUID with
/// the `ulid-keys` / `uuid-keys` feature (`COUPONS_KEY_TYPE`).
#[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
pub type RedeemerId = i64;
/// The key of a redeemer (the `ulid-keys` feature): the framework's `Ulid`, bound and stored lower
/// case as PHP's `HasUlids` writes it, and read all upper or all lower case.
#[cfg(feature = "ulid-keys")]
pub type RedeemerId = laravel::str::Ulid;
/// The key of a redeemer (the `uuid-keys` feature).
#[cfg(feature = "uuid-keys")]
pub type RedeemerId = laravel::str::Uuid;

/// The redeemer key type this build stores (`bigint`, `ulid` or `uuid`).
#[must_use]
pub const fn redeemer_key_type() -> &'static str {
    if cfg!(feature = "ulid-keys") {
        "ulid"
    } else if cfg!(feature = "uuid-keys") {
        "uuid"
    } else {
        "bigint"
    }
}

/// The key type in an error message: `integer`, `ULID` or `UUID`.
#[must_use]
pub(crate) const fn described() -> &'static str {
    if cfg!(feature = "ulid-keys") {
        "ULID"
    } else if cfg!(feature = "uuid-keys") {
        "UUID"
    } else {
        "integer"
    }
}

/// `key` as this build's redeemer key, when it fits. An integer key given as a string counts only
/// in its canonical spelling (`"5"`; never `"05"`, `"+5"` or `" 5"`), so one redeemer never
/// answers to many spellings; a ULID likewise reads all upper or all lower case, never mixed.
#[must_use]
pub(crate) fn parse(key: &RefKey) -> Option<RedeemerId> {
    #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
    {
        key.as_int()
    }
    #[cfg(feature = "ulid-keys")]
    {
        package_toolkit_for_rust_laravel::ulid::parse_one_case(&key.to_string())
    }
    #[cfg(feature = "uuid-keys")]
    {
        key.to_string().parse().ok()
    }
}

/// A stored key as the reference key a redeemer carries.
#[must_use]
#[allow(clippy::trivially_copy_pass_by_ref)] // `Copy` only under the default (integer) build
pub(crate) fn to_ref(id: &RedeemerId) -> RefKey {
    #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
    {
        RefKey::Int(*id)
    }
    #[cfg(any(feature = "ulid-keys", feature = "uuid-keys"))]
    {
        RefKey::String(id.to_string())
    }
}

#[cfg(all(test, not(any(feature = "ulid-keys", feature = "uuid-keys"))))]
mod tests {
    use super::*;

    #[test]
    fn integer_keys_are_canonical() {
        assert_eq!(parse(&RefKey::String("5".into())), Some(5));
        assert_eq!(parse(&RefKey::String("05".into())), None);
        assert_eq!(parse(&RefKey::String("+5".into())), None);
        assert_eq!(parse(&RefKey::String(" 5".into())), None);
        assert_eq!(parse(&RefKey::Int(7)), Some(7));
        assert_eq!(parse(&RefKey::String("abc".into())), None);
        assert_eq!(parse(&RefKey::String("9223372036854775807".into())), Some(i64::MAX));
        assert_eq!(parse(&RefKey::String("9223372036854775808".into())), None);
        assert_eq!(parse(&RefKey::String("-1".into())), None);
        assert_eq!(to_ref(&9), RefKey::Int(9));
        assert_eq!(redeemer_key_type(), "bigint");
    }
}
