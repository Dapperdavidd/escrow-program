#!/usr/bin/env python3
"""The client contract check.

The IDL is this program's public surface. The Rust SDK and every other client
is generated from it, so a change to it is a change to somebody else's build.
Two things are enforced here:

1.  **The committed IDL is current.** `idl/escrow.json` has to match what the
    build just produced. If it does not, the snapshot is stale and nothing
    downstream can be trusted; run `scripts/update_idl.sh`.

2.  **A client-visible change is written down.** If the contract part of the
    IDL moved relative to the base branch, `CHANGELOG.md` has to have moved
    too. "Contract part" means the IDL with every `docs` field stripped: a
    reworded comment lands in the IDL but is not something a client notices,
    so it needs a refreshed snapshot but not a changelog entry.

Usage:
    check_idl.py --generated target/idl/escrow.json --committed idl/escrow.json
                 [--base-ref origin/main]

Without `--base-ref` only check 1 runs, which is the right behaviour on a push
to main, where there is nothing to compare against.
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
from pathlib import Path
from typing import Any

CHANGELOG = "CHANGELOG.md"


def strip_docs(node: Any) -> Any:
    """The IDL with every `docs` key removed, recursively.

    Anchor copies doc comments into the IDL. They are worth keeping in the
    committed snapshot, because they are what SDK documentation is generated
    from, but they are not part of the contract: no client behaves differently
    because a sentence was reworded.
    """
    if isinstance(node, dict):
        return {k: strip_docs(v) for k, v in node.items() if k != "docs"}
    if isinstance(node, list):
        return [strip_docs(item) for item in node]
    return node


def load(path: Path) -> Any:
    try:
        return json.loads(path.read_text())
    except FileNotFoundError:
        sys.exit(f"error: {path} does not exist. Run `anchor build --ignore-keys` first.")
    except json.JSONDecodeError as exc:
        sys.exit(f"error: {path} is not valid JSON: {exc}")


def git(*args: str) -> str | None:
    """Runs git and returns stdout, or None if the command failed.

    A failure here is usually a shallow clone that does not have the base ref,
    which is a reason to skip the changelog check rather than to fail the build.
    """
    result = subprocess.run(
        ["git", *args], capture_output=True, text=True, check=False
    )
    if result.returncode != 0:
        return None
    return result.stdout


def summarise(contract: Any) -> dict[str, Any]:
    """The handful of fields worth naming in an error message."""
    return {
        "address": contract.get("address"),
        "instructions": [i.get("name") for i in contract.get("instructions", [])],
        "accounts": [a.get("name") for a in contract.get("accounts", [])],
        "events": [e.get("name") for e in contract.get("events", [])],
        "errors": [e.get("name") for e in contract.get("errors", [])],
    }


def describe_difference(old: Any, new: Any) -> list[str]:
    """Names what moved between two contracts, for the failure message."""
    before, after = summarise(old), summarise(new)
    notes: list[str] = []

    if before["address"] != after["address"]:
        notes.append(f"  program id: {before['address']} -> {after['address']}")

    for field in ("instructions", "accounts", "events", "errors"):
        gone = [n for n in before[field] if n not in after[field]]
        added = [n for n in after[field] if n not in before[field]]
        if gone:
            notes.append(f"  {field} removed: {', '.join(gone)}")
        if added:
            notes.append(f"  {field} added: {', '.join(added)}")
        if not gone and not added and before[field] != after[field]:
            notes.append(f"  {field} reordered")

    if not notes:
        notes.append(
            "  the named surface is unchanged, so the difference is in argument"
            " lists, account lists, types or error codes"
        )
    return notes


def check_snapshot_is_current(generated: Any, committed: Any) -> bool:
    if generated == committed:
        return True

    contract_moved = strip_docs(generated) != strip_docs(committed)
    print("FAIL: the committed IDL is not what the build produced.")
    if contract_moved:
        print("\nThe client contract changed:")
        for line in describe_difference(committed, generated):
            print(line)
    else:
        print("\nOnly documentation changed, but the snapshot is still stale.")
    print(
        "\nRun `scripts/update_idl.sh` and commit idl/escrow.json."
        + ("\nA CHANGELOG.md entry is required too." if contract_moved else "")
    )
    return False


def check_changelog(base_ref: str, committed_path: Path) -> bool:
    merge_base = git("merge-base", base_ref, "HEAD")
    if merge_base is None:
        print(
            f"note: cannot resolve {base_ref}, skipping the changelog check."
            " Fetch the base branch to enable it."
        )
        return True
    base = merge_base.strip()

    changed = git("diff", "--name-only", base, "HEAD")
    if changed is None:
        print("note: cannot diff against the base ref, skipping the changelog check.")
        return True
    changed_files = set(changed.split())

    if str(committed_path) not in changed_files:
        return True

    previous = git("show", f"{base}:{committed_path}")
    if previous is None:
        # The snapshot is new in this branch, which is itself worth an entry.
        print(f"note: {committed_path} is new on this branch.")
        old_contract = None
    else:
        try:
            old_contract = strip_docs(json.loads(previous))
        except json.JSONDecodeError:
            old_contract = None

    new_contract = strip_docs(json.loads(committed_path.read_text()))

    if old_contract == new_contract:
        print("The IDL changed, but only its documentation. No entry needed.")
        return True

    if CHANGELOG in changed_files:
        print(f"The client contract changed and {CHANGELOG} was updated.")
        return True

    print(f"FAIL: the client contract changed but {CHANGELOG} was not touched.")
    if old_contract is not None:
        print("\nWhat moved:")
        for line in describe_difference(old_contract, new_contract):
            print(line)
    print(
        f"\nClients and the Rust SDK are built against this IDL. Add an entry to"
        f" {CHANGELOG} describing the change and whether it breaks them."
    )
    return False


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generated", type=Path, default=Path("target/idl/escrow.json"))
    parser.add_argument("--committed", type=Path, default=Path("idl/escrow.json"))
    parser.add_argument(
        "--base-ref",
        default=None,
        help="branch to compare against; omit to skip the changelog check",
    )
    args = parser.parse_args()

    ok = check_snapshot_is_current(load(args.generated), load(args.committed))

    if ok and args.base_ref:
        ok = check_changelog(args.base_ref, args.committed)

    if ok:
        print("IDL contract check passed.")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
