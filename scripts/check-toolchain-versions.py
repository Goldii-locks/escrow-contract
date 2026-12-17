#!/usr/bin/env python3
"""Verify that Rust and stellar-cli versions agree across all config, CI, and doc files."""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def read_text(rel_path: str) -> str:
    return (ROOT / rel_path).read_text(encoding="utf-8")


def extract_one(rel_path: str, pattern: str, label: str) -> str:
    text = read_text(rel_path)
    match = re.search(pattern, text, re.MULTILINE)
    if not match:
        raise ValueError(f"{rel_path}: could not find {label}")
    return match.group(1)


def extract_all(rel_path: str, pattern: str, label: str) -> list[str]:
    text = read_text(rel_path)
    matches = re.findall(pattern, text, re.MULTILINE)
    if not matches:
        raise ValueError(f"{rel_path}: could not find {label}")
    return matches


def main() -> int:
    errors: list[str] = []

    rust_truth = extract_one(
        "rust-toolchain.toml",
        r'^channel\s*=\s*"([^"]+)"',
        "Rust toolchain channel",
    )
    stellar_truth = extract_one(
        "build/reproducible.Dockerfile",
        r"^ARG\s+STELLAR_CLI_VERSION=(\S+)",
        "STELLAR_CLI_VERSION",
    )

    rust_checks: list[tuple[str, list[str]]] = [
        (
            ".github/workflows/ci.yml",
            extract_all(".github/workflows/ci.yml", r'toolchain:\s*"([^"]+)"', "Rust toolchain"),
        ),
        (
            ".github/workflows/e2e.yml",
            extract_all(".github/workflows/e2e.yml", r'toolchain:\s*"([^"]+)"', "Rust toolchain"),
        ),
        (
            "build/reproducible.Dockerfile",
            extract_all(
                "build/reproducible.Dockerfile",
                r"FROM\s+--platform=linux/amd64\s+rust:([0-9]+\.[0-9]+\.[0-9]+)-",
                "Rust base image tag",
            ),
        ),
        (
            "README.md",
            extract_all(
                "README.md",
                r"pinned to ([0-9]+\.[0-9]+\.[0-9]+) by `rust-toolchain\.toml`",
                "Rust version in README.md",
            ),
        ),
    ]

    for rel_path, versions in rust_checks:
        for version in versions:
            if version != rust_truth:
                errors.append(
                    f"{rel_path}: Rust version {version} disagrees with rust-toolchain.toml ({rust_truth})"
                )

    stellar_checks: list[tuple[str, list[str]]] = [
        (
            ".github/workflows/ci.yml",
            extract_all(
                ".github/workflows/ci.yml",
                r'stellar/stellar-cli@[^\n]+\n\s+with:\n(?:\s+#[^\n]+\n)*\s+version:\s*"([^"]+)"',
                "stellar-cli version",
            ),
        ),
        (
            ".github/workflows/e2e.yml",
            extract_all(
                ".github/workflows/e2e.yml",
                r'stellar/stellar-cli@[^\n]+\n\s+with:\n(?:\s+#[^\n]+\n)*\s+version:\s*"([^"]+)"',
                "stellar-cli version",
            ),
        ),
        (
            "README.md",
            extract_all(
                "README.md",
                r"stellar-cli ([0-9]+\.[0-9]+\.[0-9]+)",
                "stellar-cli version in README.md",
            ),
        ),
    ]

    for rel_path, versions in stellar_checks:
        for version in versions:
            if version != stellar_truth:
                errors.append(
                    f"{rel_path}: stellar-cli version {version} disagrees with build/reproducible.Dockerfile ({stellar_truth})"
                )

    if errors:
        for err in errors:
            print(f"ERROR: {err}", file=sys.stderr)
        return 1

    print(f"Toolchain versions agree: rust={rust_truth}, stellar-cli={stellar_truth}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
