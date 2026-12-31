#!/usr/bin/env bash
#
# Builds the program inside the pinned container, which is what makes the
# bytecode reproducible.
#
# Pinning Anchor, platform-tools and --arch is necessary and is not sufficient:
# the same commit with the same pins built on macOS and on Linux produces two
# different binaries, differing in about a third of their bytes. Only a fixed
# build environment closes that gap, so the binary that gets published and
# deployed is always built here, never by a bare `anchor build`.
#
# `anchor build` stays useful for day-to-day work and for the IDL. Its output is
# the right program; it is just not the canonical bytes unless you are on Linux.
#
# Needs Docker running and solana-verify on PATH:
#   cargo install solana-verify --locked
# or the prebuilt binary from
#   https://github.com/Ellipsis-Labs/solana-verifiable-build/releases

set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

library_name="escrow"

# Read the version from Anchor.toml rather than repeating it, so this file
# cannot drift from the pin the rest of the repo builds against.
solana_version="$(sed -n 's/^solana_version = "\(.*\)"/\1/p' Anchor.toml | head -1)"
if [[ -z "$solana_version" ]]; then
  echo "error: could not read solana_version from Anchor.toml" >&2
  exit 1
fi
base_image="solanafoundation/solana-verifiable-build:${solana_version}"

if ! command -v solana-verify >/dev/null 2>&1; then
  echo "error: solana-verify is not on PATH. Install it with" >&2
  echo "  cargo install solana-verify --locked" >&2
  exit 1
fi

if ! docker info >/dev/null 2>&1; then
  echo "error: the Docker daemon is not running. Start Docker and try again." >&2
  exit 1
fi

# On Apple silicon the image only exists for linux/amd64, so this runs under
# emulation: correct, and several times slower than on an amd64 host.
echo "Building ${library_name} in ${base_image} (--arch v3)..."
solana-verify build \
  --arch v3 \
  --library-name "$library_name" \
  --base-image "$base_image"

so="target/deploy/${library_name}.so"
if [[ ! -f "$so" ]]; then
  echo "error: the build did not produce $so" >&2
  exit 1
fi

echo
echo "$so"
echo "  size   $(wc -c < "$so" | tr -d ' ') bytes"
echo "  sha256 $(
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$so" | cut -d' ' -f1
  else
    shasum -a 256 "$so" | cut -d' ' -f1
  fi
)"
