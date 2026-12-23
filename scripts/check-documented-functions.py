#!/usr/bin/env python3
"""Fail if a public escrow contract function is named in no markdown file.

The contract exposes public functions that clients depend on. A function with
no mention in any markdown file (README.md, SPEC.md, docs, ...) is invisible to
someone writing a client from the documentation. This check scans lib.rs for
public functions (excluding test-only helpers) and verifies each name appears
somewhere in the repository's markdown files.
"""
import os
import re
import sys

CONTRACT_SRC = "contracts/milestone-escrow/src/lib.rs"
SKIP_DIRS = {".git", "target", "node_modules", "dist", "bindings"}
PUBLIC_FN = re.compile(r"\bpub\s+fn\s+([a-z_][a-z0-9_]*)\s*\(")
IDENT = r"(?<![A-Za-z0-9_]){}(?![A-Za-z0-9_])"


def public_functions():
    """Return sorted public function names defined in the escrow contract."""
    with open(CONTRACT_SRC, encoding="utf-8", errors="replace") as handle:
        source = handle.read()

    names = set()
    for match in PUBLIC_FN.finditer(source):
        # Skip test-only helpers guarded by #[cfg(test)] directly above.
        look_back = source[max(0, match.start() - 160):match.start()]
        if "#[cfg(test)]" in look_back:
            continue
        names.add(match.group(1))
    return sorted(names)


def markdown_text():
    """Return the concatenated text of every markdown file in the repo."""
    chunks = []
    for root, dirs, files in os.walk("."):
        dirs[:] = [name for name in dirs if name not in SKIP_DIRS]
        for filename in files:
            if not filename.endswith(".md"):
                continue
            path = os.path.join(root, filename)
            with open(path, encoding="utf-8", errors="replace") as handle:
                chunks.append(handle.read())
    return "\n".join(chunks)


def mentioned(text, name):
    return re.search(IDENT.format(re.escape(name)), text) is not None


def main():
    names = public_functions()
    if not names:
        print(f"No public functions found in {CONTRACT_SRC}")
        return 1

    docs = markdown_text()
    missing = [name for name in names if not mentioned(docs, name)]

    if missing:
        print(f"Public functions missing from all markdown files: {len(missing)}\n")
        for name in missing:
            print(f"  {name}")
        print(
            "\nDocument each function in README.md, SPEC.md or "
            "contracts/milestone-escrow/SPEC.md (and any other markdown file)."
        )
        return 1

    print(f"Public functions: all {len(names)} appear in markdown")
    return 0


if __name__ == "__main__":
    sys.exit(main())
