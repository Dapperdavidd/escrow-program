# Design

How the escrow program is put together, and why it is put together that way.
The [README](../README.md) covers what the program does; this covers the
account layout, the two state machines, and the decisions that are easy to get
wrong on a second reading.

The threat model is a separate document: [`THREAT_MODEL.md`](THREAT_MODEL.md).

## Accounts

Two accounts per deal, both PDAs, both derived from values the client already
knows. Nothing is stored off chain and there is no global registry account to
contend on.

### `Escrow`

| | |
| --- | --- |
| Seeds | `["escrow", buyer, escrow_id_le_bytes]` |
| Size | 717 bytes, fixed |
| Owner | this program |
| Rent payer | buyer, refunded on close |

```text
  8  Anchor discriminator
  1  version
  1  bump
  1  vault_bump
128  buyer, seller, arbiter, mint        (4 x 32)
  8  escrow_id
 24  total, released, refunded           (3 x 8)
 24  deadline, review_window, created_at (3 x 8)
  1  status
  1  milestone_count
520  milestones                          (8 x 65)
---
717
```

Each `Milestone` is 65 bytes: `amount`, `released`, `refunded` (8 each),
`state` (1), `evidence_hash` (32), `delivered_at` (8).

### Vault

| | |
| --- | --- |
| Seeds | `["vault", escrow]` |
| Type | SPL token account, created by `create_escrow` |
| Mint | the escrow's pinned mint |
| Authority | the `Escrow` PDA |

The authority is the point. The vault's authority is a PDA of this program, so
this program is the only thing that can sign a transfer out of it. There is no
admin key, no upgrade-time escape hatch over the funds, and no path where a
party's own signature moves tokens out of the vault directly.

## State machines

### Escrow

```text
Created --fund--> Funded --(every milestone terminal)--> Completed
   |
   +--cancel_unfunded--> closed
```

`Completed` is written in exactly one place, `Escrow::settle_if_finished`, and
only when every live milestone is terminal. `close_escrow` therefore has only
one thing to check. That is deliberate: a status check that accepted more than
one point in the lifecycle is how an escrow gets closed halfway through.

### Milestone

| From | Via | To |
| --- | --- | --- |
| `Pending` | `mark_delivered` (seller) | `Delivered` |
| `Pending` | `release` (buyer, pays a deposit early) | `Released` |
| `Delivered` | `release` (buyer) | `Released` |
| `Delivered` | `claim_after_review` (seller, after the window) | `Released` |
| `Pending` or `Delivered` | `open_dispute` (buyer or seller) | `Disputed` |
| `Disputed` | `resolve_dispute` (arbiter) | `Resolved` |
| `Pending` | `refund_expired` (anyone, after the deadline) | `Refunded` |

`Released`, `Resolved` and `Refunded` are terminal. A partial release leaves
the milestone where it was and only moves it to `Released` when its remaining
balance hits zero, so `Delivered -> Delivered` is a normal, repeatable step.

## The five invariants

These are the properties the fuzz harness checks after every instruction in
every generated sequence (`tests/src/invariants.rs`, driven by `fuzz/`).
They are the shortest honest statement of what the program promises.

1. Once funded, `vault balance == total - released - refunded`.
2. For every milestone, `released + refunded <= amount`.
3. Tokens leaving the vault only land in the buyer's or the seller's token
   account.
4. A milestone in a terminal state never changes again.
5. The escrow is `Completed` if and only if every milestone is terminal.

Invariant 1 holds for escrowed money, not for the vault's literal balance in
every circumstance: anyone can transfer tokens into a token account, so a
stranger can inflate the vault at will. See "Dust in the vault" below for how
that is handled and why the surplus is deliberately not counted.

## Decisions

### One payout function

Every token movement out of the vault goes through `Payout::send` in
`vault.rs`. There is one function to read when you want to know how funds can
leave, and one place a signed CPI is constructed. `VaultClosure` is the only
other thing that touches the vault, and it closes it.

The callers are responsible for checking the destination, which they all do
through `require_party_account` before calling `send`. Anchor's own token
constraints would catch a wrong destination too, but checking in the program
lets it fail with `InvalidDestination`, which is a specific error the tests can
assert on rather than a generic constraint violation.

### The mint is vetted once and pinned

`create_escrow` runs `mint_policy::assert_supported` and writes the mint onto
the escrow account. Every later instruction takes the mint through
`has_one = mint`, so there is no instruction that can be handed a different
one. Vetting once at creation also means the cost of parsing Token-2022
extensions is paid once per deal rather than once per release.

### The mint policy is an allowlist

Token-2022 extensions can break the vault's promise in ways that are invisible
from the outside: a transfer fee means less arrives than was sent, a transfer
hook can fail a payout at the mint authority's whim, a permanent delegate can
move tokens straight out of the vault, and a pausable mint can trap them. So
`mint_policy.rs` names the extensions that *cannot* change a raw balance or
block a transfer and refuses everything else, including extensions that do not
exist yet. Deny-by-default is the only version of this check that stays correct
as Token-2022 grows.

### Fixed-length milestone array

`milestones` is `[Milestone; 8]` rather than a `Vec`, so the account size is
known at creation and never needs a realloc. `milestone_count` records how many
entries are real, and `live_milestones()` is the only way the program reads
them. The cost is 65 bytes of rent per unused slot; the gain is that no
instruction ever resizes an account holding money.

### `Escrow` is boxed everywhere

`Account<'info, Escrow>` holds its deserialised value inline, and 717 bytes of
it on an instruction that also has several token accounts stops fitting in the
4 KB BPF stack frame. `Box<Account<'info, Escrow>>` moves it to the heap for
the price of one allocation. It is boxed on every instruction, not just the
ones that need it, so the instructions stay uniform and nobody has to rediscover
this when adding an account.

### The buyer picks `escrow_id`

It is a seed, so the buyer can run several deals at once without colliding, and
a client can derive the address of a deal it is about to create. It also means
an `escrow_id` can only be used once per buyer: re-creating a live deal fails
on the `init` constraint.

### `review_window` is taken as `u32` and stored as `i64`

The instruction argument is unsigned so a negative review window cannot be
expressed, and the stored field is signed so it can be added to a timestamp
without a cast at every use. The addition is checked anyway.

### `refund_expired` has no signer

The only destination it will pay is the buyer's own token account, so letting
anyone call it gives nothing away, and it means a buyer who is not watching —
or who has lost their keys — still gets paid back by a keeper bot. It refunds
only `Pending` milestones: the seller has done something on a `Delivered` or
`Disputed` one, so those belong to the review window or the arbiter, not to a
blanket refund.

It also collects every pending milestone and pays once, so the compute cost is
flat whether one milestone is refunded or eight.

### A dispute freezes one milestone, not the deal

Disputing is per-milestone so one side cannot freeze a whole deal by objecting
to a single shipment. The rest of the milestones carry on. A dispute also moves
the milestone out of `Delivered`, which closes the `claim_after_review` route
for it — that is how the buyer stops a claim they disagree with.

### The arbiter chooses a split and nothing else

`resolve_dispute` takes one number, `seller_amount`, and sends the rest to the
buyer. Both destinations are checked against the parties pinned at creation, so
an arbiter who passes their own token account gets `InvalidDestination`. The
arbiter cannot release an undisputed milestone, cannot refund, cannot close the
deal, and cannot be a party to it (`create_escrow` requires three distinct
wallets).

### `cancel_unfunded` is separate from `close_escrow`

Both end a deal and return rent, and folding them into one instruction would
mean a single status check that accepts either end of the lifecycle. Two
instructions with one precondition each is harder to get wrong than one
instruction with a disjunction.

### Dust in the vault

Anyone can transfer tokens into any token account, including the vault. If
closing required an empty vault, a stranger could leave one unit in it and
strand the buyer's rent forever for the price of dust. So `VaultClosure` sweeps
whatever is in the vault to the buyer first and then closes it. The surplus is
not added to `refunded`, which tracks escrowed money only; it is a gift from
whoever sent it. The `VaultNotEmpty` check after the sweep is unreachable and is
kept as a guard against a future change that stops sweeping.

### Events go through `emit_cpi!`

Program logs get truncated, and an indexer that misses a `MilestoneReleased` has
no way to know it missed one. `emit_cpi!` writes events as a self-CPI whose
instruction data survives in the transaction, so events can be read back from
the transaction itself. The cost is an extra account (`event_authority`) on
every instruction.

### Overflow checks are on in release

`[profile.release]` sets `overflow-checks = true`. Arithmetic on amounts is part
of the threat model, so the few compute units it costs are worth more than the
units saved. The program also uses `checked_add` / `checked_sub` explicitly on
every amount path and returns `MathOverflow`, so the profile setting is a second
line of defence rather than the primary one.

### `version` on the account

Every escrow is stamped with `ESCROW_VERSION`. Nothing reads it yet. It is there
so a future release that changes the layout can reject accounts it does not
understand instead of misreading an old one as a new one.

## What is deliberately not here

- **No admin or upgrade authority over funds.** There is no instruction that
  moves tokens anywhere but to the two parties.
- **No fees.** No protocol cut, no fee account, nothing to configure.
- **One mint per deal.** The mint is pinned at creation.
- **No partial refunds before the deadline.** The buyer's early exit is a
  release to the seller or a dispute, not a self-refund.
- **No on-chain delivery proof.** `mark_delivered` anchors a 32-byte hash. What
  it hashes, and whether it is true, is off-chain business.
