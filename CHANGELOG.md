# Changelog

All notable changes to this program are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## What counts as a breaking change

The program's public surface is its **IDL** — instruction names, argument
order and types, account order, account names, the `Escrow` account layout,
event fields, and error codes. Clients and the
[Rust SDK](https://github.com/Dapperdavidd/escrow-rust-sdk) are built against
it, and the SDK is wired to consume what this repo publishes: it has a workflow
that runs its suite on a release dispatch from here. That dispatch has not fired
yet, because `SDK_DISPATCH_TOKEN` is unset, so the v0.1.0 release logged a
warning and the SDK has to be pointed at it by hand. Any change a client would
notice is a breaking change and needs an entry here. CI compares the generated IDL against the committed one and fails on a
difference without a changelog entry.

Specifically breaking, even when the Rust source looks compatible:

- adding, removing or reordering an instruction argument
- adding, removing or reordering an account on an instruction
- renaming anything that appears in the IDL
- changing a field's type or the `Escrow` account's layout
- inserting a variant into the middle of `EscrowError`, which shifts every
  later error code
- changing which errors an instruction can return

Not breaking: comments, documentation, internal helpers, test changes, and
appending a new variant to the end of `EscrowError`.

## [Unreleased]

### Added

- `scripts/verifiable_build.sh`, which builds the program inside
  `solanafoundation/solana-verifiable-build:4.4.2` — the same agave version
  `Anchor.toml` pins.

### Changed

- The bytecode that gets published and deployed is now built in that container
  instead of by a bare `anchor build`.

  The v0.1.0 release exposed the reason. Pinning Anchor 1.2.2, platform-tools
  v1.57 and `--arch v3` is necessary for a reproducible build and is not
  sufficient: the tagged commit built on the Linux runner gave `7a07c9b7...` at
  310,760 bytes, and the same commit built on macOS gave `75084685...` at
  311,376 bytes, differing in about a third of their bytes. The embedded host
  path (`/home/runner` against `/Users/runner`) accounts for one of the 616, so
  there is a codegen difference underneath as well.

  A container build run on macOS reproduces `7a07c9b7...` exactly, so the Linux
  CI build was already the canonical one and the macOS host build was the
  outlier. The devnet program has been upgraded to it: the deployed bytecode,
  the `v0.1.0` release artefact and a container build anyone runs are now one
  binary. That also means the SDK's suite is exercising the bytes that are on
  chain, which it previously was not.

  Both workflows build the `.so` this way, and every downstream CI job tests
  the artefact from that build.

- The IDL is generated with `anchor idl build` rather than taken from
  `anchor build`.

  It comes out of a host `cargo test` pass under the `idl-build` feature and
  never involves the SBF toolchain, so the container build no longer has to be
  run twice to get both outputs. The generated JSON is identical to what
  `anchor build` emitted apart from a trailing newline, which
  `scripts/update_idl.sh` strips so that a no-op refresh leaves
  `idl/escrow.json` byte-identical to the IDL already published.

- Re-baselined the compute figures against the container-built bytecode. Every
  instruction moved by 0.1% or less — the macOS codegen difference was real but
  negligible in compute terms.

- The devnet program is registered as a verified build. The upgrade authority
  signed an on-chain PDA recording the repository URL and commit
  `9c3c72d94520a5bc1eaf9851bf3e9dbe548ceabb`, and OtterSec's verifier rebuilt
  that commit independently and confirmed it matches the deployed program hash
  `f4bf4c62...`. Note that `solana-verify`'s `--remote` flag is deprecated as of
  0.6.2: registering is now `verify-from-repo` followed by
  `remote submit-job`, and `verify-from-repo` defaults to `--arch v0`, so the v3
  flag has to be passed there too.

## [0.1.0] - 2026-12-30

The first tagged release, and the point the IDL is frozen at: everything the
IDL names is now a compatibility promise. The release carries `escrow.so`,
`escrow.json` and their checksums. The Rust SDK is set up to run its suite
against them, but the notification did not fire — `SDK_DISPATCH_TOKEN` is unset
— so that has to be started by hand. Deployed to devnet at
`HRzHDTzf8JGePsqPWykkMzRSP1W7HxC9sqQaLM8Y4Rcb`.

### Added

- The escrow program: two PDAs per deal, the escrow state machine, and all ten
  instructions — `create_escrow`, `fund`, `cancel_unfunded`, `mark_delivered`,
  `release`, `claim_after_review`, `open_dispute`, `resolve_dispute`,
  `refund_expired`, `close_escrow`.
- Token-2022 mint policy: an allowlist of extensions that cannot change a raw
  balance or block a transfer, with everything else refused at creation.
- Events on every instruction, emitted with `emit_cpi!` so indexers do not lose
  them to truncated logs.
- LiteSVM test harness (`tests/`): a `World` holding the SVM and the parties, a
  `DealBuilder` for the account matrix, and the five invariants as a reusable
  checker.
- Per-instruction tests covering every success path and every error each
  instruction returns.
- Signer matrix: every instruction called by every role that should not be able
  to call it, plus every instruction with its signature stripped.
- End-to-end scenarios: happy path, partial release, claim after review, a 70/30
  dispute split, refund after the deadline, and one deal taken through every
  ending it has.
- Fuzz harness (`fuzz/`): random instruction sequences, amounts and clock jumps,
  checking the five invariants after every instruction. 128 cases locally,
  10,000 in CI via `PROPTEST_CASES`.
- Compute-unit benchmarks (`bench/`): one measurement per instruction against
  the compiled program, a committed `baseline.json`, and a `--check` mode that
  fails on a drift of more than 10% in either direction. Measurements run
  against a deterministic world, because Anchor's on-chain bump derivation makes
  the cost depend on the party addresses.
- `World::deterministic` in the test harness, which seeds its keypairs from a
  counter so the benchmarks are reproducible. Tests keep using `World::new`.
- Committed IDL snapshot (`idl/escrow.json`) and the client contract check
  (`scripts/check_idl.py`), which enforces the rule above: the snapshot has to
  match the build, and a change to the contract — the IDL with doc comments
  stripped — has to come with a `CHANGELOG.md` entry. `scripts/update_idl.sh`
  refreshes the snapshot.
- CI (`.github/workflows/ci.yml`): formatting, clippy, the program build, the
  client contract check, the test suite, the fuzz sweep at 10,000 cases, and the
  compute-unit regression check.
- Release workflow (`.github/workflows/release.yml`): on a `v*` tag, builds the
  program, refuses a tag that disagrees with the workspace version, re-runs the
  client contract check so the binary and the IDL cannot disagree, publishes
  `escrow.so`, `escrow.json` and their checksums with the program IDs per
  cluster, and dispatches to the SDK repo.
- `docs/DESIGN.md` — account layout, both state machines, and the reasoning
  behind the decisions that are easy to misread.
- `docs/THREAT_MODEL.md` — 22 threats, each linked to the test that proves the
  mitigation, plus the residual risks that are accepted rather than fixed.
- Deployed to devnet at `HRzHDTzf8JGePsqPWykkMzRSP1W7HxC9sqQaLM8Y4Rcb`, with the
  on-chain bytecode read back and checked against the local build. The README
  records the programdata address, the upgrade authority and the hash.

### Changed

- The program ID is now `HRzHDTzf8JGePsqPWykkMzRSP1W7HxC9sqQaLM8Y4Rcb`.

  The previous value was a placeholder written in when the program was
  scaffolded. No keypair for it existed anywhere, and nothing was deployed at it
  on devnet or mainnet, so the address could never have been deployed to or
  upgraded. Nothing was lost by changing it, and nothing published depended on
  it; had it been found after a release, the fix would have been a breaking
  change to every client.

  The keypair now exists and lives outside the repo, because `target/` is
  ignored and anything inside it goes when it is deleted. See the README for
  where it belongs at build and deploy time.

  The program ID feeds `find_program_address`, so this moved the compute figures
  as well as `idl/escrow.json`; both were regenerated.

- The program build pins `--arch v3` and `--tools-version v1.57`.

  This entry previously recorded a pin on `--arch v0`, justified by v3 not
  being loadable. That was half right and drew the wrong conclusion. Agave 4.x
  validates a *new deployment* against the newest enabled SBPF version, so a v0
  upload is refused outright with `Detected sbpf_version required by the
  executable which are not enabled` — while the same clusters keep executing v0
  programs deployed earlier, which is why Token-2022 and the associated token
  program still run on devnet as v0. The v0 pin could never have reached any
  cluster; it was only ever a local-test pin.

  Anchor 1.2.2 already defaults to v3 and 1.0.2 defaulted to v0, so the flag
  stays pinned for the original reason as well: unpinned, the emitted bytecode
  depends on which Anchor happens to be installed.

  The toolchain is pinned for an unrelated reason: the compute figures are
  measured against the bytecode, and they moved by about 17% between
  platform-tools v1.52 and v1.57 — well past the 10% the regression check
  allows. Unpinned, that check would fail on a drift nobody could act on.

  Both workflows and `scripts/update_idl.sh` pin both flags, and the README
  explains why neither is optional.

- The host toolchain moved to agave 4.4.2 and Rust 1.97.1.

  Agave 3.1.14 refuses to upload a v3 binary, failing the ELF client-side
  before anything reaches the network, so deploying at all needed a 4.x CLI.
  Anza stopped publishing macOS binaries after 4.4.2, so that is the newest one
  available on an Apple machine; it deploys to the 4.5.x clusters without
  trouble. `cargo-build-sbf` 4.5.0 defaults to platform-tools v1.57, which this
  project already pinned.

  The CLI version is itself part of the build inputs: `Anchor.toml` names the
  solana version, and moving it from 3.1.14 to 4.4.2 changed the emitted binary
  — the same length, different bytes. The build is deterministic either way, two
  clean builds agreeing byte for byte, but only once the CLI is pinned too,
  which is why `Anchor.toml`, both workflows and the README all name 4.4.2 now.
  The devnet program was upgraded so the bytecode on chain is the one this
  source builds.

  Rust went to 1.97.1, pinned in `rust-toolchain.toml`, because the solana 4.x
  crates that litesvm pulls in require it.

- litesvm 0.10.0 to 0.18.6, with `solana-account` 4.7, `solana-message` 4.6,
  `solana-transaction` 4.3 and `solana-system-interface` 3.3 to match.

  litesvm 0.10 cannot load v3 bytecode, so the harness had to move with the
  build. The upgrade needed no changes to the harness or to any test — only to
  the version requirements — because litesvm keeps `solana-instruction`,
  `solana-keypair`, `solana-signer` and `solana-program-error` on 3.x, and the
  harness only touches those narrow surfaces.

- Re-baselined the compute figures against the v3 bytecode.

  Every instruction that makes a token CPI got 14% to 35% cheaper, and the two
  that make none moved by 0.2%, so the saving is in call handling rather than
  anything the program does differently. `create_escrow` is now the most
  expensive instruction at 25,330 units; under v0 that was `resolve_dispute`.

### Known gaps

- Not deployed to mainnet. The devnet program is a registered verified build,
  but that says the bytes on chain are the bytes this source compiles to — it
  does not say the code is correct, and nothing here has been audited.
- The release workflow ran for v0.1.0 and published the binary, the IDL and
  their checksums, so the publishing half is proven. The notification half is
  not: it needs the `SDK_DISPATCH_TOKEN` secret, which is unset, so the run
  logged a warning instead and the SDK repo has to be pointed at a release by
  hand.
- The devnet upgrade authority is a plain keypair, not a multisig. That is
  residual risk #1 in the threat model, accepted on devnet and still open for
  mainnet.
- No Pinocchio port of the hot instructions (a stretch goal).
