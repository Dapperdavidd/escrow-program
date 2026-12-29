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

# --arch v3: Agave 4.x validates a new deployment against the newest enabled
# SBPF version, so a v0 upload is refused outright even though those clusters
# still execute v0 programs deployed earlier. Anchor 1.2.2 already defaults to
# v3 and 1.0.2 defaulted to v0, so leaving it unpinned makes the bytecode depend
# on which Anchor happens to be installed. Loading v3 in the harness needs
# litesvm 0.18 or newer.
# --tools-version is pinned for an unrelated reason: the compute baseline is
# measured against this bytecode, and the figures moved by about 17% between
# platform-tools v1.52 and v1.57 — more than the 10% the check allows.
echo "Building the program..."
anchor build --ignore-keys --arch v3 --tools-version v1.57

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
