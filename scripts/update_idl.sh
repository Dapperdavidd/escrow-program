#!/usr/bin/env bash
#
# Refreshes the committed IDL snapshot after a change to the program.
#
# The snapshot in idl/escrow.json is what clients and the Rust SDK are built
# against, and CI fails if it is not what the build produces. Run this whenever
# the program's public surface moves, then commit the result together with a
# CHANGELOG.md entry describing the change.
#
# --ignore-keys: target/deploy/escrow-keypair.json is a build artifact and is
# not committed, so Anchor mints a throwaway one whose public key does not match
# declare_id!. The ID in the source is the real one. Never answer this with
# `anchor keys sync`, which rewrites the committed program ID to the throwaway.

set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

echo "Building the program..."
anchor build --ignore-keys

if [[ ! -f target/idl/escrow.json ]]; then
  echo "error: the build did not produce target/idl/escrow.json" >&2
  exit 1
fi

mkdir -p idl
cp target/idl/escrow.json idl/escrow.json

if git diff --quiet -- idl/escrow.json 2>/dev/null; then
  echo "idl/escrow.json is unchanged."
  exit 0
fi

echo
echo "idl/escrow.json updated. Review the diff:"
echo
git --no-pager diff --stat -- idl/escrow.json || true
echo
echo "If the contract changed and not just its documentation, add a CHANGELOG.md"
echo "entry in the same commit. CI checks for one."
