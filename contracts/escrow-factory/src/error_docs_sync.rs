//! Keeps the "Factory error codes" table in README.md in sync with the
//! factory's `Error` enum (#1118), following the pattern of
//! `event_docs_sync`: a variant added without a README row fails here.

extern crate std;

use std::string::String;
use std::vec::Vec;

const SRC: &str = include_str!("lib.rs");
const README: &str = include_str!("../../../README.md");
const SECTION: &str = "\n### Factory error codes";

/// `(code, name)` for every variant of `pub enum Error` in lib.rs.
fn enum_variants() -> Vec<(u32, String)> {
    let start = SRC
        .find("pub enum Error {")
        .expect("factory Error enum not found");
    let body = &SRC[start..];
    let end = body.find("\n}").expect("factory Error enum is not closed");
    let mut variants = Vec::new();
    for line in body[..end].lines().skip(1) {
        let t = line.trim();
        if t.starts_with("//") || t.is_empty() {
            continue;
        }
        if let Some((name, code)) = t.trim_end_matches(',').split_once('=') {
            let code: u32 = code.trim().parse().expect("non-numeric error code");
            variants.push((code, String::from(name.trim())));
        }
    }
    variants
}

/// `(code, name)` for every row of the README's factory error table.
fn documented_rows() -> Vec<(u32, String)> {
    let start = README
        .find(SECTION)
        .expect("README.md has no \"### Factory error codes\" section");
    let section = &README[start + SECTION.len()..];
    let section = match section.find("\n#") {
        Some(end) => &section[..end],
        None => section,
    };
    let mut rows = Vec::new();
    for line in section.lines() {
        let cells: Vec<&str> = line.trim().split('|').map(str::trim).collect();
        // "| 1001 | `NotInitialized` | ... |" splits into ["", code, name, meaning, ""].
        if cells.len() < 4 {
            continue;
        }
        if let Ok(code) = cells[1].parse::<u32>() {
            rows.push((code, String::from(cells[2].trim_matches('`'))));
        }
    }
    rows
}

#[test]
fn every_factory_error_has_a_readme_row() {
    let variants = enum_variants();
    let rows = documented_rows();
    assert!(
        !variants.is_empty(),
        "no variants parsed from the factory Error enum"
    );
    for variant in &variants {
        assert!(
            rows.contains(variant),
            "factory error {} `{}` has no row in README.md \"Factory error codes\"",
            variant.0,
            variant.1
        );
    }
}

#[test]
fn every_readme_factory_error_row_matches_a_variant() {
    let variants = enum_variants();
    for row in documented_rows() {
        assert!(
            variants.contains(&row),
            "README.md documents factory error {} `{}`, which the enum does not define",
            row.0,
            row.1
        );
    }
}
