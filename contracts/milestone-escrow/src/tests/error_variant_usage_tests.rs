//! Doc-sync guard: every `Error` variant that is not explicitly retained must
//! be constructed in non-test, non-comment code, so a documented error cannot
//! silently become unreachable.
//!
//! The enum and the contract source are read with `include_str!` (the same
//! pattern as `event_docs_sync_tests.rs`).

extern crate std;

use std::collections::BTreeSet;
use std::string::{String, ToString};
use std::vec::Vec;

const LIB_SRC: &str = include_str!("../lib.rs");
const MATH_SRC: &str = include_str!("../math.rs");

/// Marker the enum docs use for a variant that is kept only so off-chain
/// decoders of the error code space stay valid.
const RETAINED_MARKER: &str = "Retained for error-code stability";

/// Variants that are intentionally never constructed. Keep this list in step
/// with the `Retained for error-code stability` docs on the enum: adding a
/// variant here without that doc (or vice versa) fails
/// `retained_list_matches_enum_docs`.
const RETAINED: &[&str] = &[
    "DisputeAlreadyRaised",            // 24
    "MultiSigEmptyBalance",            // 25
    "TaxWithholdingInProgress",        // 26
    "PlatformFeeAllocationInProgress", // 27
    "EmergencyPauseInProgress",        // 28
    "TimeExtInProgress",               // 33
    "PaymentStreamingInProgress",      // 34
];

/// A variant and whether its doc comment marks it retained.
struct Variant {
    name: String,
    retained: bool,
}

/// Parse `pub enum Error { ... }` from source, reading each variant's docs.
fn enum_variants(src: &str) -> Vec<Variant> {
    let start = src.find("pub enum Error {").expect("Error enum not found");
    let body = &src[start..];
    let end = body.find("\n}").expect("Error enum is not closed");
    let mut variants = Vec::new();
    let mut doc = String::new();
    for line in body[..end].lines().skip(1) {
        let t = line.trim();
        if let Some(d) = t.strip_prefix("///") {
            doc.push_str(d);
            doc.push(' ');
        } else if t.starts_with("//") || t.starts_with("#[") || t.is_empty() {
            continue;
        } else if let Some((name, _)) = t.split_once('=') {
            // Doc lines wrap, so normalise whitespace before matching the marker.
            let flat = doc.split_whitespace().collect::<Vec<_>>().join(" ");
            variants.push(Variant {
                name: name.trim().to_string(),
                retained: flat.contains(RETAINED_MARKER),
            });
            doc.clear();
        }
    }
    variants
}

/// Remove comments, string-literal contents and items gated by `#[cfg(test)]`,
/// leaving only code that can run in the deployed contract.
fn non_test_code(src: &str) -> String {
    let b = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
        } else if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                i += 1;
            }
            i += 2;
        } else if b[i] == b'"' {
            i += 1;
            while i < b.len() && b[i] != b'"' {
                if b[i] == b'\\' {
                    i += 1;
                }
                i += 1;
            }
            i += 1;
            out.push_str("\"\"");
        } else if src[i..].starts_with("#[cfg(test)]") {
            // Skip the attribute and the whole item it gates.
            i += "#[cfg(test)]".len();
            let mut depth = 0usize;
            while i < b.len() {
                match b[i] {
                    b'"' => {
                        i += 1;
                        while i < b.len() && b[i] != b'"' {
                            if b[i] == b'\\' {
                                i += 1;
                            }
                            i += 1;
                        }
                    }
                    b'{' => depth += 1,
                    b'}' => {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            i += 1;
                            break;
                        }
                    }
                    b';' if depth == 0 => {
                        i += 1;
                        break;
                    }
                    _ => {}
                }
                i += 1;
            }
        } else {
            out.push(b[i] as char);
            i += 1;
        }
    }
    out
}

/// True if `code` contains `Error::<name>` as a whole identifier.
fn constructs(code: &str, name: &str) -> bool {
    let needle = std::format!("Error::{name}");
    let mut rest = code;
    while let Some(pos) = rest.find(&needle) {
        let after = &rest[pos + needle.len()..];
        let boundary = after
            .chars()
            .next()
            .is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
        if boundary {
            return true;
        }
        rest = after;
    }
    false
}

/// Variants that are neither retained nor constructed anywhere in `code`.
fn unreachable_variants(variants: &[Variant], code: &str, retained: &[&str]) -> Vec<String> {
    variants
        .iter()
        .filter(|v| !retained.contains(&v.name.as_str()) && !constructs(code, &v.name))
        .map(|v| v.name.clone())
        .collect()
}

fn contract_code() -> String {
    let mut code = non_test_code(LIB_SRC);
    code.push_str(&non_test_code(MATH_SRC));
    code
}

#[test]
fn every_non_retained_error_variant_is_constructed() {
    let variants = enum_variants(LIB_SRC);
    assert!(variants.len() > 30, "enum parse found too few variants");
    let missing = unreachable_variants(&variants, &contract_code(), RETAINED);
    assert!(
        missing.is_empty(),
        "documented Error variants never constructed in non-test code: {missing:?}. \
         Construct them, remove them, or mark them `{RETAINED_MARKER}` and add them to RETAINED."
    );
}

#[test]
fn retained_list_matches_enum_docs() {
    let documented: BTreeSet<String> = enum_variants(LIB_SRC)
        .into_iter()
        .filter(|v| v.retained)
        .map(|v| v.name)
        .collect();
    let listed: BTreeSet<String> = RETAINED.iter().map(|s| s.to_string()).collect();
    assert_eq!(
        documented, listed,
        "RETAINED must list exactly the variants documented as `{RETAINED_MARKER}`"
    );
}

#[test]
fn retained_variants_are_really_unused() {
    let code = contract_code();
    let used: Vec<&&str> = RETAINED.iter().filter(|n| constructs(&code, n)).collect();
    assert!(
        used.is_empty(),
        "variants marked retained are constructed again, drop the retained mark: {used:?}"
    );
}

#[test]
fn detects_a_new_variant_with_no_use() {
    let enum_src =
        "pub enum Error {\n    /// used\n    Live = 1,\n    /// never built\n    Ghost = 2,\n}";
    let variants = enum_variants(enum_src);
    let code = non_test_code("fn f() -> Error { Error::Live }");
    assert_eq!(unreachable_variants(&variants, &code, &[]), ["Ghost"]);
}

#[test]
fn ignores_uses_in_comments_strings_and_test_items() {
    let variants = enum_variants("pub enum Error {\n    Ghost = 1,\n}");
    let src = r#"
        // Err(Error::Ghost)
        /* Error::Ghost */
        fn f() { let _ = "Error::Ghost"; }
        #[cfg(test)]
        mod tests { fn t() { let _ = Error::Ghost; } }
    "#;
    assert_eq!(
        unreachable_variants(&variants, &non_test_code(src), &[]),
        ["Ghost"]
    );
}

#[test]
fn matches_whole_identifiers_only() {
    assert!(constructs("Err(Error::Paused)", "Paused"));
    assert!(!constructs("Err(Error::PausedForever)", "Paused"));
}
