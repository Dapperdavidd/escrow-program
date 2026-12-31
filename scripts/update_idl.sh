#!/usr/bin/env bash
#
# Refreshes the committed IDL snapshot after a change to the program.
#
# The snapshot in idl/escrow.json is what clients and the Rust SDK are built
# against, and CI fails if it is not what the build produces. Run this whenever
# the program's public surface moves, then commit the result together with a
# CHANGELOG.md entry describing the change.

set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

# `anchor idl build` rather than `anchor build`: the IDL comes out of a host
# `cargo test` pass under the idl-build feature and does not involve the SBF
# toolchain at all, so this is both quicker and honest about what it produces.
# It deliberately does not emit a .so — the canonical bytecode is built in the
# pinned container by scripts/verifiable_build.sh, because a bare `anchor build`
# gives different bytes on macOS and on Linux.
#
# It prints to stdout and reads target/idl/escrow.json if that file is already
# there, so redirecting straight into it truncates the file and then fails to
# parse it. Write somewhere else and move.
echo "Generating the IDL..."
mkdir -p target/idl
anchor idl build > target/idl/escrow.json.raw
# `anchor build`, which the published v0.1.0 IDL came from, writes no trailing
# newline; `anchor idl build` adds one. $(cat) strips it, so a no-op refresh
# leaves the snapshot byte-identical to the IDL already published and vendored
# downstream instead of churning its hash.
printf '%s' "$(cat target/idl/escrow.json.raw)" > target/idl/escrow.json
rm -f target/idl/escrow.json.raw

if [[ ! -s target/idl/escrow.json ]]; then
  echo "error: anchor idl build produced nothing" >&2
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
