//! The `coupons:*` console commands, with the PHP twin's names, options and output.

use laravel::console::{Console, command};

use crate::codes;
use crate::error::CouponsError;
use crate::handle::coupons;

/// Immediately expire coupons (an admin kill-switch).
#[command("coupons:expire")]
pub async fn expire(
    /// Expire only the coupon with this code.
    #[arg(long)]
    code: Option<String>,
    console: &mut Console,
) -> laravel::Result<u8> {
    // Only an absent --code means every coupon: a blank one is refused, never read as "all".
    if code.as_deref().is_some_and(|code| codes::normalize(code).is_empty()) {
        console.error("The --code option needs a coupon code; omit it to expire every coupon.");
        return Ok(1);
    }
    let count = coupons().await?.expire_all(code.as_deref()).await?;
    console.info(format!("Expired {count} coupon(s)."));
    Ok(0)
}

/// Prune coupons that expired more than the given number of days ago.
#[command("coupons:prune")]
pub async fn prune(
    /// Prune coupons expired more than this many days ago.
    #[arg(long, default_value = "30")]
    days: String,
    /// Permanently delete instead of soft deleting.
    #[arg(long)]
    force: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    // A window that is not a whole number is refused rather than read as 0, which would prune
    // every expired coupon.
    let Some(window) = whole_number(&days) else {
        console.error(format!(
            "The --days option must be a whole number of days, \"{days}\" given."
        ));
        return Ok(1);
    };
    match coupons().await?.prune(window, force).await {
        Ok(pruned) => {
            console.info(format!("Pruned {pruned} coupon(s)."));
            Ok(0)
        }
        Err(error @ CouponsError::NegativePruneWindow { .. }) => {
            console.error(error.to_string());
            Ok(1)
        }
        Err(error) => Err(error.into()),
    }
}

/// PHP's `FILTER_VALIDATE_INT`: surrounding whitespace, an optional sign, no leading zeros, and
/// within 64 bits.
fn whole_number(value: &str) -> Option<i64> {
    let value = value.trim_matches([' ', '\t', '\n', '\r', '\u{b}']);
    let digits = value.strip_prefix(['+', '-']).unwrap_or(value);
    if digits.is_empty()
        || !digits.bytes().all(|byte| byte.is_ascii_digit())
        || (digits.len() > 1 && digits.starts_with('0'))
    {
        return None;
    }
    value.strip_prefix('+').unwrap_or(value).parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_numbers_follow_filter_validate_int() {
        assert_eq!(whole_number("30"), Some(30));
        assert_eq!(whole_number(" 7 "), Some(7));
        assert_eq!(whole_number("+5"), Some(5));
        assert_eq!(whole_number("-3"), Some(-3));
        assert_eq!(whole_number("0"), Some(0));
        assert_eq!(whole_number("-0"), Some(0));
        for invalid in ["", "abc", "1.5", "07", "1e3", "+", "99999999999999999999"] {
            assert_eq!(whole_number(invalid), None, "{invalid}");
        }
    }
}
