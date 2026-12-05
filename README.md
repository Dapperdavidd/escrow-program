# Escrow Program

A Solana program, written in Rust with Anchor, that locks USDC for a cross-border deal and releases it milestone by milestone.

> **Status:** in development. See the [roadmap](#roadmap) for what's done and what's next.

## The problem

An importer paying a supplier abroad has two bad options: pay up front and trust the supplier, or pay on delivery and make the supplier trust them. This program removes that trust gap. Funds are locked where neither side can grab them, released as goods arrive, refunded if they don't, and split by an arbiter if the two sides disagree.

## How it works

Every escrow has three named parties and one open role. The program enforces who can do what. Nothing depends on an off-chain server.

| Role | Can do |
| --- | --- |
| Buyer | Create and fund the escrow, release milestones (in full or in part), open a dispute, close the escrow when it ends |
| Seller | Mark a milestone delivered with an evidence hash, claim a delivered milestone after the review window, open a dispute |
| Arbiter | Split a disputed milestone between buyer and seller. Nothing else |
| Anyone | Trigger the refund of undelivered milestones after the deadline |

Example: a buyer locks 25,000 USDC across three milestones. The seller ships the first batch and submits the hash of the bill of lading. Only part of it arrives, so the buyer releases 6,000 of the 10,000 milestone. If the buyer goes silent, the seller can claim after the review window. If the seller disappears, the buyer gets the undelivered funds back after the deadline.

### Milestone lifecycle

```mermaid
stateDiagram-v2
    [*] --> Pending
    Pending --> Delivered: mark_delivered (seller)
    Pending --> Released: release (buyer, early)
    Delivered --> Released: release / claim_after_review
    Pending --> Disputed: open_dispute
    Delivered --> Disputed: open_dispute
    Disputed --> Resolved: resolve_dispute (arbiter)
    Pending --> Refunded: refund_expired (after deadline)
    Released --> [*]
    Resolved --> [*]
    Refunded --> [*]
```

A partial release keeps the milestone in `Delivered` until its balance reaches zero. The escrow is `Completed` once every milestone is `Released`, `Resolved` or `Refunded`.

## Program design

One program, two PDAs per deal:

| Account | Seeds | Holds |
| --- | --- | --- |
| `Escrow` | `["escrow", buyer, escrow_id]` | Parties, mint, deadline, review window, totals, status, up to 8 milestones |
| Vault (token account) | `["vault", escrow]` | The locked tokens. Its authority is the `Escrow` PDA, so only the program can move them |

### Instructions

| Instruction | Signer | What it does |
| --- | --- | --- |
| `create_escrow` | Buyer | Creates the escrow and vault with parties, mint, milestones, deadline and review window |
| `fund` | Buyer | Moves the total into the vault with `transfer_checked` |
| `cancel_unfunded` | Buyer | Closes an escrow that was never funded and returns rent |
| `mark_delivered` | Seller | Marks a milestone delivered and stores the evidence hash |
| `release` | Buyer | Sends all or part of a milestone to the seller |
| `claim_after_review` | Seller | Releases the rest of a delivered milestone once the review window has passed |
| `open_dispute` | Buyer or seller | Freezes a milestone until the arbiter rules |
| `resolve_dispute` | Arbiter | Splits the milestone's remaining balance between seller and buyer |
| `refund_expired` | Anyone | Refunds every pending milestone to the buyer after the deadline |
| `close_escrow` | Buyer | Closes the vault and escrow once everything is settled, rent back to the buyer |

Events are emitted with `emit_cpi!` so indexers never lose them to truncated logs.

## Security

The core promise: locked funds can only ever go to the buyer or the seller, and only through the rules above.

The full threat model lives in [`docs/THREAT_MODEL.md`](docs/THREAT_MODEL.md). Each threat links to the test that proves the mitigation. It covers things like an arbiter trying to pay themselves, substituted accounts, wrong mints, double release, overflow, missing signer checks, hostile Token-2022 mints and revived closed accounts.

A fuzz harness checks these invariants after every instruction in random sequences:

1. Once funded, vault balance = `total - released - refunded`.
2. For every milestone, `released + refunded <= amount`.
3. Tokens leaving the vault only land in the buyer's or seller's token account.
4. A milestone in a final state never changes again.
5. The escrow is `Completed` if and only if every milestone is in a final state.

## Testing

- **LiteSVM integration tests:** one file per instruction, plus end-to-end scenarios (happy path, partial release, claim after review, 70/30 dispute split, refund after deadline).
- **Signer matrix:** every instruction called with every wrong role, expecting failure.
- **Fuzzing:** random instruction sequences, amounts and clock jumps, checking the invariants above.
- **Client contract check:** CI fails if the IDL changes in a way clients would notice without a changelog entry.
- **Compute benchmarks:** compute units per instruction, published below. CI fails on a regression over 10%.

### Running it

```sh
anchor build --arch v0 --tools-version v1.57                   # the .so the tests load
cargo test --workspace                                         # tests, signer matrix, 128 fuzz cases
PROPTEST_CASES=10000 cargo test -p escrow-fuzz --profile fuzz   # the sweep CI runs
cargo run -p escrow-bench                                      # compute units
python3 scripts/check_idl.py                                   # client contract check
```

Neither build flag is optional, and every build site in the repo pins both.

`--arch v0` picks the SBPF bytecode version. Anchor 1.2.2 defaults to `--arch v3`, which neither LiteSVM nor mainnet loads today, while Anchor 1.0.2 defaulted to v0 — so left unpinned, the bytecode depends on which Anchor is installed, and the tests fail to load the program at all with `InvalidAccountData`.

`--tools-version` pins the compiler. The compute figures below are measured against this bytecode, and they moved by about 17% between platform-tools v1.52 and v1.57 — well past the 10% the regression check allows — so an unpinned toolchain would fail that check for no reason anyone could act on.

### Compute units

Measured against the compiled program in LiteSVM, on a deal of 3 milestones
(10,000 / 8,000 / 7,000 USDC) with a 30-day deadline and a 7-day review window.
Regenerate with `cargo run -p escrow-bench -- --update`.

| Instruction | Compute units |
| --- | --- |
| `create_escrow` | 29,352 |
| `fund` | 20,871 |
| `cancel_unfunded` | 15,291 |
| `mark_delivered` | 8,682 |
| `release` | 23,104 |
| `claim_after_review` | 23,273 |
| `open_dispute` | 8,510 |
| `resolve_dispute` | 34,816 |
| `refund_expired` | 28,195 |
| `close_escrow` | 15,301 |

`resolve_dispute` is the most expensive, because it is the only instruction that
makes two transfers. `create_escrow` is next, initialising both accounts and
vetting the mint. `refund_expired` scales with the number of pending milestones,
the figure above being all three of them. All of them sit well inside the
200,000-unit default limit, so no client needs a compute budget instruction.

## Releases and the SDK

The Rust SDK lives in its own repo: [escrow-rust-sdk](https://github.com/Dapperdavidd/escrow-rust-sdk). The two repos connect through releases, not shared code.

Every version tag publishes a GitHub release with the IDL, the compiled `.so` and its hash, and the program IDs per cluster. The release workflow then notifies the SDK repo, which tests itself against the new binary before anything merges.

`.github/workflows/release.yml` runs on any `v*` tag. It refuses a tag that disagrees with the workspace version, and it re-runs the client contract check, so a release cannot ship a binary and an IDL that do not match. Notifying the SDK repo needs an `SDK_DISPATCH_TOKEN` secret with permission to dispatch there; without it the release still publishes and the step logs a warning.

### The deploy keypair

The program ID in `declare_id!` and `Anchor.toml` is the public key of a keypair that is **not** in this repo and must not be. `target/` is ignored and gets deleted, which takes any keypair inside it with it, so the real one lives outside the tree and needs its own backup. Losing it means the program can never be upgraded at that address again.

To build or deploy against the declared ID, put it where Anchor looks first:

```sh
cp <your backup>/escrow-program-keypair.json target/deploy/escrow-keypair.json
solana-keygen pubkey target/deploy/escrow-keypair.json   # must match declare_id!
```

Without it, `anchor build` mints a throwaway keypair and stops on a program ID mismatch. That is what `--ignore-keys` is for, and it is correct in CI, which only ever builds the bytecode and never deploys. Do not answer that mismatch with `anchor keys sync` unless the keypair in `target/deploy` really is the one you intend to ship: it rewrites the committed program ID to match whatever is sitting there.

## Repo layout

```text
programs/escrow/        Anchor program
programs/escrow-pino/   Pinocchio port (stretch)
tests/                  LiteSVM integration tests, signer matrix
fuzz/                   fuzz harness
bench/                  compute-unit benchmarks and baseline
idl/escrow.json         committed IDL, the client contract
scripts/                IDL check and refresh
docs/DESIGN.md          account layout, state machine, decisions
docs/THREAT_MODEL.md
CHANGELOG.md
```

## Roadmap

- [x] **M1. Core program:** `create_escrow`, `fund`, `release` (full and partial), `close_escrow` end to end; `docs/DESIGN.md`
- [x] **M2. Delivery, disputes, refunds:** remaining instructions, every error code tested, signer matrix passing
- [x] **M3. Security pass:** threat model complete, fuzzing invariants over 10,000+ sequences in CI, Token-2022 extension policy enforced
- [ ] **M4. Release pipeline:** tagged releases with IDL, binary and program IDs; SDK repo notified on release
- [ ] **M5. Polish:** devnet deployment with a verifiable build, compute-unit table, CI regression check — table and regression check done, deployment outstanding
- [ ] **Stretch:** Pinocchio port of the hot instructions with a side-by-side compute-unit comparison

## Out of scope for v1

Frontends, fiat on-ramps, KYC, automatic proof of delivery, multiple tokens per escrow, protocol fees.

## Built with

Rust, Anchor, SPL Token / Token-2022, LiteSVM, proptest.
