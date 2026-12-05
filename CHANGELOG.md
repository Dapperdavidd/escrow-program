# Changelog

All notable changes to this program are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## What counts as a breaking change

The program's public surface is its **IDL** — instruction names, argument
order and types, account order, account names, the `Escrow` account layout,
event fields, and error codes. Clients and the
[Rust SDK](https://github.com/Dapperdavidd/escrow-rust-sdk) are built against
it, so any change a client would notice is a breaking change and needs an entry
here. CI compares the generated IDL against the committed one and fails on a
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

The program has not been released yet. Everything below is the road to the
first tagged version; there is no deployed program to be compatible with and
the IDL is not yet frozen.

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

- The program build pins `--arch v0` and `--tools-version v1.57`.

  Anchor 1.2.2 defaults to `--arch v3` where 1.0.2 defaulted to v0, so which
  SBPF bytecode the build emitted depended on which Anchor happened to be
  installed. v3 is not loadable by LiteSVM or by mainnet today, so the test
  harness stopped being able to load the program at all
  (`Instruction(InvalidAccountData)`), and a release built that way could not
  have been deployed.

  The toolchain is pinned for a related reason: the compute figures are measured
  against the bytecode, and they moved by about 17% between platform-tools v1.52
  and v1.57 — well past the 10% the regression check allows. Unpinned, that
  check would fail on a drift nobody could act on.

  Both workflows and `scripts/update_idl.sh` pin both flags, and the README
  explains why neither is optional.

### Known gaps

- Not deployed to any cluster, and no verifiable build.
- Nothing has run in CI yet. Both workflows are written but no push has
  exercised them, so they are unproven against a real runner.
- The release workflow has never run either, and the half of it that notifies
  the SDK repo needs an `SDK_DISPATCH_TOKEN` secret and a listener on that side.
  Without the secret a release still publishes; the SDK just is not told.
- No Pinocchio port of the hot instructions (a stretch goal).
