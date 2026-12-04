//! Coupon codes: the canonical form every write and lookup uses, and generated codes in the
//! configured format (the PHP `CodeFormat`).

use crate::error::CouponsError;
use icu_properties::CodePointMapData;
use icu_properties::props::{GeneralCategory, GeneralCategoryGroup};

/// The shortest generated code.
pub const MIN_LENGTH: i64 = 4;

/// The longest generated code.
pub const MAX_LENGTH: i64 = 64;

/// The fewest distinct symbols an alphabet may have.
pub const MIN_SYMBOLS: usize = 2;

/// The canonical form of a code: surrounding whitespace (Unicode spaces, zero-width space and
/// BOM included) trimmed, then upper-cased with the full Unicode mapping (`straße` → `STRASSE`).
/// Codes are case-insensitive, so matching and uniqueness never depend on the database collation.
///
/// ```
/// use coupons_for_rust_laravel::codes::normalize;
///
/// assert_eq!(normalize("\u{a0} summer "), "SUMMER");
/// ```
#[must_use]
pub fn normalize(code: &str) -> String {
    code.trim_matches(is_trimmed).to_uppercase()
}

/// PHP's `[\s\p{Z}\x{200B}\x{FEFF}]`.
fn is_trimmed(character: char) -> bool {
    character.is_whitespace()
        || matches!(character, '\u{200B}' | '\u{FEFF}')
        || GeneralCategoryGroup::Separator.contains(category(character))
}

fn category(character: char) -> GeneralCategory {
    CodePointMapData::<GeneralCategory>::new().get(character)
}

/// The alphabet split into symbols (by character), upper-cased like every code.
///
/// # Errors
///
/// [`CouponsError::InvalidCharset`] when it holds whitespace or control characters, repeats a
/// symbol (case-insensitively) or has fewer than [`MIN_SYMBOLS`] symbols.
pub fn symbols(charset: &str) -> Result<Vec<String>, CouponsError> {
    let invalid = |reason: String| CouponsError::InvalidCharset { reason };
    // PHP's `[\s\p{C}]`: whitespace, and control, format, private-use and unassigned characters.
    if charset
        .chars()
        .any(|character| character.is_whitespace() || GeneralCategoryGroup::Other.contains(category(character)))
    {
        return Err(invalid("must not contain whitespace or control characters".to_owned()));
    }
    let symbols: Vec<String> = charset.chars().map(|symbol| symbol.to_uppercase().collect()).collect();
    let mut unique = symbols.clone();
    unique.sort();
    unique.dedup();
    if unique.len() != symbols.len() {
        return Err(invalid(
            "must not contain duplicate symbols (case-insensitively)".to_owned(),
        ));
    }
    if symbols.len() < MIN_SYMBOLS {
        return Err(invalid(format!("must contain at least {MIN_SYMBOLS} symbols")));
    }
    Ok(symbols)
}

/// One candidate code: `length` symbols, each drawn uniformly by `pick` (which returns an index
/// below its argument).
pub(crate) fn generate(symbols: &[String], length: i64, pick: &(dyn Fn(usize) -> usize + Send + Sync)) -> String {
    (0..length)
        .map(|_| symbols.get(pick(symbols.len())).map_or("", String::as_str))
        .collect()
}

/// A uniform index below `bound` from the thread's CSPRNG (`ChaCha`, seeded by the OS).
pub(crate) fn secure_pick(bound: usize) -> usize {
    rand::random_range(0..bound.max(1))
}
