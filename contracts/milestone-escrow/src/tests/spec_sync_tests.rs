// #1196: Every public entry point must appear in SPEC.md, and every event
// topic listed for it in SPEC.md must actually be emitted by the contract.
//
// What this test suite guards against:
//
// 1. A developer adds or renames a public function in lib.rs and forgets to
//    add or update its mention in SPEC.md entirely.
// 2. A developer lists an event topic in a SPEC.md table row for a function
//    that has had its event removed (the original bug in issues #1183 / #1184:
//    `epspltref` for `emergency_pause_split_refund`, which publishes nothing).
//
// Approach:
//
// - Parse lib.rs for `pub fn <name>(` patterns that are NOT guarded by
//   `#[cfg(test)]`.  These are the contract's real entry points.
// - Assert each extracted name appears (backtick-quoted) somewhere in SPEC.md.
// - Parse SPEC.md for Markdown table rows whose first column is a backtick-
//   quoted function name and whose last column is a backtick-quoted topic.
// - Assert each such topic exists as `symbol_short!("topic")` in lib.rs.
//
// Known exemptions from SPEC.md coverage:
//
// - initialize, initialize_with_dispute_timeout, initialize_with_funding_mode,
//   initialize_with_arbiter_fee -- test-only constructor variants, gated by
//   #[cfg(test)] and excluded from the source scan already.
// - token -- thin token-address accessor; no state machine role.
// - milestone_count -- thin read-only getter.
// - get_escrow_state -- composite snapshot getter; no state transition.
// - get_milestone_due_at -- read-only getter.
// - get_pending_multisig_config -- read-only getter.
// - propose_treasury_update, apply_treasury_update -- treasury management
//   helpers not yet covered by the main spec table.

extern crate std;
use std::string::ToString;

const SRC: &str = include_str!("../lib.rs");
const SPEC: &str = include_str!("../../SPEC.md");

// Functions that exist in lib.rs but are intentionally absent from SPEC.md.
const SPEC_EXEMPTIONS: &[&str] = &[
    // test-only constructor variants
    "initialize",
    "initialize_with_dispute_timeout",
    "initialize_with_funding_mode",
    "initialize_with_arbiter_fee",
    // thin accessors / getters with no spec table row
    "token",
    "milestone_count",
    "get_escrow_state",
    "get_milestone_due_at",
    "get_pending_multisig_config",
    // treasury management helpers
    "propose_treasury_update",
    "apply_treasury_update",
    "get_treasury",
    "get_pending_treasury",
];

// ---------------------------------------------------------------------------
// Source scanner
// ---------------------------------------------------------------------------

/// Returns every `pub fn <name>` found in `src` that is NOT immediately
/// preceded (within 120 characters) by `#[cfg(test)]`.
fn entry_points_in_source(src: &str) -> std::vec::Vec<std::string::String> {
    let needle = "pub fn ";
    let mut names = std::vec::Vec::new();
    let mut offset = 0usize;
    let mut rest = src;

    while let Some(rel) = rest.find(needle) {
        let abs = offset + rel;
        let after = &rest[rel + needle.len()..];

        let name_end = match after.find('(') {
            Some(e) => e,
            None => break,
        };
        let name = after[..name_end].trim();

        // Only plain snake_case identifiers.
        if !name.is_empty() && is_snake_case_ident(name) {
            let look_back_start = abs.saturating_sub(120);
            let mut start = look_back_start;
            while !src.is_char_boundary(start) {
                start += 1;
            }
            let look_back = &src[start..abs];
            if !look_back.contains("#[cfg(test)]") {
                names.push(name.to_string());
            }
        }

        offset += rel + needle.len();
        rest = &src[offset..];
    }

    names
}

/// True when every character is alphanumeric or `_` and the first character is
/// a lowercase letter or underscore (a snake_case function/topic name, never
/// a capitalized status word like `Pending`).
fn is_snake_case_ident(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_lowercase() || c == '_' => {}
        _ => return false,
    }
    name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

// ---------------------------------------------------------------------------
// SPEC.md mention check
// ---------------------------------------------------------------------------

/// Returns true if `spec` mentions the entry point as a code span that starts
/// with the backtick immediately preceding `name` (`` `name``).  This matches
/// both table rows (``| `name` |``) and prose mentions such as
/// `` `get_arbiter_fee_bps() -> u32` ``.
fn spec_mentions(spec: &str, name: &str) -> bool {
    let target = std::format!("`{}", name);
    let mut rest = spec;
    while let Some(pos) = rest.find(&target) {
        let after = &rest[pos + target.len()..];
        // The next character must not continue the identifier (e.g. the
        // needle `fun` must not match the longer name `fund_milestone`
        // differently -- `rest` starts with "`fun", so `after` starts at the
        // char right after `name`; it must be a non-identifier character such
        // as '`', '(', ' ' or newline).
        let continues_identifier = after
            .chars()
            .next()
            .map(|c| c.is_ascii_alphanumeric() || c == '_')
            .unwrap_or(false);
        if !continues_identifier {
            return true;
        }
        rest = after;
    }
    false
}

// ---------------------------------------------------------------------------
// SPEC.md event-column scanner
// ---------------------------------------------------------------------------

/// For each Markdown table row in SPEC.md whose first column is a backtick-
/// quoted plain identifier and whose last column is also backtick-quoted,
/// returns `(function_name, event_topic)`.
///
/// Rows whose last column is `none` or any non-backtick value are skipped.
fn spec_event_pairs(spec: &str) -> std::vec::Vec<(std::string::String, std::string::String)> {
    let mut pairs = std::vec::Vec::new();
    for line in spec.lines() {
        let trimmed = line.trim();
        // Must be a table data row that starts with a backticked first cell
        // and ends with a closing pipe.
        if !trimmed.starts_with("| `") || !trimmed.ends_with('|') {
            continue;
        }
        let cols: std::vec::Vec<&str> = trimmed
            .split('|')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if cols.len() < 2 {
            continue;
        }

        // First column: backtick-quoted plain identifier.
        let first = cols[0];
        let fn_name = first
            .strip_prefix('`')
            .and_then(|f| f.strip_suffix('`'))
            .unwrap_or("");
        if fn_name.is_empty() || !is_snake_case_ident(fn_name) {
            continue;
        }

        // Last column: backtick-quoted plain identifier => event topic.
        let last = cols[cols.len() - 1];
        let topic = last
            .strip_prefix('`')
            .and_then(|t| t.strip_suffix('`'))
            .unwrap_or("");
        if !topic.is_empty() && is_snake_case_ident(topic) {
            pairs.push((fn_name.to_string(), topic.to_string()));
        }
    }
    pairs
}

// ---------------------------------------------------------------------------
// Source event check
// ---------------------------------------------------------------------------

/// Returns true if `src` contains `symbol_short!("topic")`.
fn src_emits(src: &str, topic: &str) -> bool {
    let needle = "symbol_short!(\"";
    let mut rest = src;
    while let Some(pos) = rest.find(needle) {
        let after = &rest[pos + needle.len()..];
        let end = match after.find('"') {
            Some(e) => e,
            None => return false,
        };
        if &after[..end] == topic {
            return true;
        }
        rest = &after[end..];
    }
    false
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

/// Every public entry point in lib.rs (excluding test-only variants and known
/// exemptions) must appear as a backtick-quoted name somewhere in SPEC.md.
#[test]
fn every_entry_point_is_mentioned_in_spec() {
    let source_fns = entry_points_in_source(SRC);
    let exemptions: std::collections::BTreeSet<&str> = SPEC_EXEMPTIONS.iter().copied().collect();

    let mut missing = std::vec::Vec::new();
    for name in &source_fns {
        if exemptions.contains(name.as_str()) {
            continue;
        }
        if !spec_mentions(SPEC, name) {
            missing.push(name.clone());
        }
    }

    if !missing.is_empty() {
        for name in &missing {
            std::eprintln!(
                "pub fn `{}` is defined in lib.rs but `{}` does not appear in SPEC.md",
                name,
                name
            );
        }
        panic!(
            "{} entry point(s) not mentioned in SPEC.md (see stderr above)",
            missing.len()
        );
    }
}

/// Every event topic listed in a SPEC.md table row must be emitted by the
/// contract.  This directly catches the stale-event bugs from #1183 and #1184:
/// a topic removed from lib.rs that was not removed from SPEC.md will fail
/// this test.
#[test]
fn every_spec_table_event_exists_in_source() {
    let pairs = spec_event_pairs(SPEC);
    assert!(
        !pairs.is_empty(),
        "spec_event_pairs found no (fn, event) pairs in SPEC.md -- check the parser"
    );

    let mut failures = std::vec::Vec::new();
    for (fn_name, topic) in &pairs {
        if !src_emits(SRC, topic) {
            failures.push((fn_name.clone(), topic.clone()));
        }
    }

    if !failures.is_empty() {
        for (fn_name, topic) in &failures {
            std::eprintln!(
                "SPEC.md lists event `{}` for `{}`, but lib.rs has no symbol_short!(\"{}\") call",
                topic,
                fn_name,
                topic
            );
        }
        panic!(
            "{} SPEC.md event topic(s) not found in lib.rs (see stderr above)",
            failures.len()
        );
    }
}

/// Sanity check: the source scanner must find the core entry points.
#[test]
fn source_scanner_finds_known_entry_points() {
    let fns: std::collections::BTreeSet<std::string::String> =
        entry_points_in_source(SRC).into_iter().collect();
    for name in &[
        "fund",
        "accept_job",
        "mark_delivered",
        "approve_milestone",
        "raise_dispute",
        "resolve_dispute",
        "emergency_pause",
        "upgrade",
        "migrate",
    ] {
        assert!(
            fns.contains(*name),
            "entry_points_in_source missed `{}`",
            name
        );
    }
    // Test-only variants must be excluded.
    assert!(
        !fns.contains("initialize"),
        "entry_points_in_source included test-only `initialize`"
    );
}

/// Sanity check: the SPEC mention helper must find core entry points.
#[test]
fn spec_mentions_known_entry_points() {
    for name in &[
        "__constructor",
        "fund",
        "mark_delivered",
        "approve_milestone",
        "raise_dispute",
        "resolve_dispute",
        "emergency_pause",
        "upgrade",
        "get_job",
    ] {
        assert!(
            spec_mentions(SPEC, name),
            "spec_mentions returned false for `{}`",
            name
        );
    }
}

/// Sanity check: the event-pair scanner must return pairs and must not emit
/// `none` as a topic (those rows should be skipped).
#[test]
fn event_scanner_skips_none_rows() {
    let pairs = spec_event_pairs(SPEC);
    assert!(!pairs.is_empty(), "spec_event_pairs returned no pairs");
    for (fn_name, topic) in &pairs {
        assert_ne!(
            topic.as_str(),
            "none",
            "spec_event_pairs returned `none` as a topic for `{}`",
            fn_name
        );
    }
}
