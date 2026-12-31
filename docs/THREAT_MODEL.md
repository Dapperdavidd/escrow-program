# Threat model

Every threat below links to the test that proves the mitigation. Test
references are `file::test_name` under `tests/tests/`, so
`release.rs::rejects_a_release_of_zero` is a `#[test]` of that name in
`tests/tests/release.rs`.

The design this is written against is in [`DESIGN.md`](DESIGN.md).

## The promise

**Locked funds can only ever go to the buyer or the seller named when the
escrow was created, and only through the rules in the README.**

Everything here is an attempt to break that sentence.

## Scope

In scope: the on-chain program, its account validation, its arithmetic, and the
token flows it authorises. Any signer, including the three named parties, is
treated as potentially hostile.

Out of scope, and not defended against here:

- **Off-chain truth.** `mark_delivered` anchors a 32-byte hash. Whether the
  goods actually shipped is not knowable on chain, and a seller who marks a
  milestone delivered and ships nothing is a dispute, not a bug.
- **A colluding or negligent arbiter.** The arbiter can split a disputed
  milestone any way they like, including 100% to either side. That is their job.
  The program limits *where* the money can go, not whether the ruling is fair.
  Picking a trustworthy arbiter is the buyer and seller's problem.
- **Key loss and key theft.** A stolen buyer key can release funds. The one
  concession to key loss is that `refund_expired` needs no signature, so a buyer
  who has lost their keys still gets undelivered funds back.
- **Solana itself.** Runtime, SPL Token, Token-2022 and the validator set are
  assumed to behave as documented.
- **Program upgrade authority.** Whoever holds it can replace the program. See
  "Residual risks".

## Trust assumptions

| Party | Trusted for |
| --- | --- |
| Buyer | Nothing. Can only release, dispute, cancel an unfunded deal, and close a settled one |
| Seller | Nothing. Can only mark delivery, claim after the window, and dispute |
| Arbiter | The fairness of a split, and nothing else. Cannot move funds outside a dispute, cannot choose a destination |
| Anyone | Nothing. Can trigger `refund_expired`, which pays only the buyer |

## Threats

### T1 — The arbiter pays themselves

The arbiter picks the amounts, so the obvious attack is to pass their own token
account as a destination.

Both destinations are checked against the buyer and seller pinned at creation
by `require_party_account`, which fails with `InvalidDestination`.
`create_escrow` also requires three distinct wallets, so the arbiter cannot
quietly *be* a party.

- `resolve_dispute.rs::the_arbiter_cannot_pay_themselves` — tries the arbiter's
  account on both sides of the split, asserts `InvalidDestination`, and asserts
  the vault is untouched
- `create_escrow.rs::rejects_a_buyer_who_is_also_the_arbiter`
- `create_escrow.rs::rejects_a_seller_who_is_also_the_arbiter`

### T2 — The arbiter moves funds without a dispute

`resolve_dispute` requires the milestone to be `Disputed`, and only the buyer or
seller can open a dispute. The arbiter has no other instruction.

- `resolve_dispute.rs::cannot_resolve_a_milestone_that_is_not_disputed`
- `open_dispute.rs::neither_the_arbiter_nor_a_stranger_can_open_a_dispute`
- `signer_matrix.rs::no_instruction_accepts_a_signer_outside_its_role`

### T3 — Paying out the same milestone twice

A second payout on a settled milestone would drain the vault below what the
remaining milestones need.

A milestone's state goes terminal when its balance reaches zero, and every
payout path refuses a terminal milestone. `resolve_dispute` marks `Resolved`
unconditionally, so a split cannot be replayed even when it awarded zero to one
side.

- `release.rs::cannot_release_a_settled_milestone_again`
- `resolve_dispute.rs::cannot_resolve_the_same_dispute_twice`
- `refund_expired.rs::cannot_be_run_twice`
- `claim_after_review.rs::cannot_claim_a_milestone_that_was_never_delivered`

### T4 — Paying out more than a milestone holds

Every payout is bounded by `Milestone::remaining()`, which is
`amount - released - refunded`.

- `release.rs::rejects_more_than_the_milestone_has_left`
- `resolve_dispute.rs::rejects_a_split_bigger_than_the_milestone`
- `claim_after_review.rs::only_claims_what_the_buyer_has_not_already_paid`
- `refund_expired.rs::refunds_only_what_the_buyer_has_not_already_released`
- `resolve_dispute.rs::only_splits_what_the_milestone_has_left`

### T5 — Double-spending across paths

The dangerous version of T3 is not one instruction twice but two different
instructions against the same money: release then claim, refund then release,
dispute then claim.

All of them share one balance (`remaining()`) and one state machine, so the
second attempt finds either a terminal milestone or a zero balance. A dispute
moves a milestone out of `Delivered`, which closes the claim route.

- `claim_after_review.rs::a_dispute_closes_the_claim_route`
- `release.rs::cannot_release_a_disputed_milestone`
- `refund_expired.rs::leaves_delivered_and_disputed_milestones_alone`
- `scenarios.rs::one_deal_that_ends_every_way_it_can` — one deal taken through
  release, claim, dispute and refund together
- the fuzz harness, which checks invariants 1, 2 and 4 after every instruction
  in random sequences (`fuzz/`)

### T6 — Substituted accounts

Passing a vault, escrow, or token account the program did not expect.

The vault is constrained by `seeds = [VAULT_SEED, escrow]` with the stored
`vault_bump`, so only the real vault for that escrow is accepted. The escrow
itself is a PDA of `["escrow", buyer, escrow_id]`. The parties and the mint are
pinned at creation and re-checked with `has_one` on every instruction that uses
them.

- `release.rs::rejects_a_vault_that_is_not_the_escrow_pda`
- `refund_expired.rs::rejects_a_vault_that_is_not_the_escrow_pda`
- `fund.rs::rejects_a_vault_that_is_not_the_escrow_pda`
- `create_escrow.rs::rejects_an_escrow_account_at_the_wrong_address`
- `fund.rs::rejects_a_source_account_the_buyer_does_not_own`

### T7 — Redirecting a payout to a third party

Every destination goes through `require_party_account`, which checks both the
owner and the mint against the pinned values.

- `release.rs::refuses_to_pay_anyone_but_the_seller`
- `claim_after_review.rs::refuses_to_pay_anyone_but_the_seller`
- `refund_expired.rs::refuses_to_pay_anyone_but_the_buyer`
- the fuzz harness checks invariant 3 — that tokens leaving the vault only ever
  land in the buyer's or seller's account — after every instruction

### T8 — Settling with the wrong mint

A token account on a different mint, or a second mint substituted for the
pinned one, would let a payout be satisfied in a worthless token.

The mint is pinned at creation and carried by `has_one = mint`;
`require_party_account` checks each destination's mint;
and `transfer_checked` carries the mint and decimals.

- `mint_policy.rs::an_escrow_cannot_be_settled_with_another_mint`
- `release.rs::refuses_a_seller_account_on_another_mint`
- `resolve_dispute.rs::rejects_destinations_on_another_mint`
- `fund.rs::rejects_a_source_account_on_another_mint`

### T9 — Hostile Token-2022 mints

A mint authority can attach extensions that break the vault's promise from
outside the program: a transfer fee means less arrives than was sent, a transfer
hook can fail payouts at will, a permanent delegate can move tokens straight out
of the vault, and a pausable mint can trap them.

`mint_policy.rs` is an allowlist of extensions that cannot change a raw balance
or block a transfer. Everything else is refused at creation, including
extensions that do not exist yet.

- `mint_policy.rs::refuses_a_transfer_fee_mint`
- `mint_policy.rs::refuses_a_transfer_hook_mint`
- `mint_policy.rs::refuses_a_permanent_delegate_mint`
- `mint_policy.rs::one_allowed_extension_does_not_excuse_a_refused_one`
- `mint_policy.rs::accepts_the_original_spl_token_program`
- `mint_policy.rs::accepts_a_plain_token_2022_mint`
- `mint_policy.rs::accepts_an_extension_that_cannot_touch_a_balance`

### T10 — Missing or wrong signer

The classic Solana bug: an account read for its address but never checked to
have signed, or a role check omitted on one instruction out of ten.

Each instruction names its signer and ties it to the escrow with `has_one`;
`open_dispute`, which has two valid signers, checks in the handler. The signer
matrix is table-driven over every instruction × every actor, so adding an
instruction without a row is a visible omission.

- `signer_matrix.rs::no_instruction_accepts_a_signer_outside_its_role` — every
  instruction against buyer, seller, arbiter and an outsider, fresh state per
  attempt
- `signer_matrix.rs::no_instruction_runs_without_its_signature` — builds each
  instruction for its rightful signer, then clears the signer flag
- `release.rs::only_the_buyer_can_release`
- `claim_after_review.rs::only_the_seller_can_claim`
- `resolve_dispute.rs::only_the_arbiter_can_resolve`
- `mark_delivered.rs::only_the_seller_can_mark_delivery`
- `cancel_unfunded.rs::only_the_buyer_can_cancel`
- `close_escrow.rs::only_the_buyer_can_close`
- `refund_expired.rs::anyone_can_trigger_it` — pins the one deliberate absence
  of a signer

### T11 — Arithmetic overflow

Amounts are `u64` and timestamps are `i64`. An overflow in a total or a window
could wrap a balance check.

Every amount path uses `checked_add` / `checked_sub` and returns `MathOverflow`;
`remaining()` is checked subtraction; the review-window deadline is a
`checked_add` on `delivered_at`; and `overflow-checks = true` is kept on in
release builds as a second line of defence.

- `create_escrow.rs::rejects_milestones_whose_sum_overflows`
- `release.rs::rejects_a_release_of_zero`
- the fuzz harness, which generates amounts up to 120% of a milestone and
  checks invariant 2 (`released + refunded <= amount`) after every instruction

The `delivered_at + review_window` overflow has no dedicated test; it is guarded
by `checked_add` in `claim_after_review.rs` and reachable only with a
`delivered_at` near `i64::MAX`, which the clock does not produce.

### T12 — Reviving a closed account

An escrow address that has been closed, re-funded by an attacker and
re-interpreted as live state.

Anchor zeroes the discriminator on close, so any instruction pointed at the dead
address fails to deserialise. Re-creating the same `escrow_id` while a deal is
live fails on the `init` constraint.

- `close_escrow.rs::a_closed_escrow_address_cannot_be_reused`
- `create_escrow.rs::an_escrow_id_can_only_be_used_once`

### T13 — Closing a deal that is not finished

Closing mid-flight would hand back rent and orphan the vault.

`close_escrow` requires `Completed`, which is written in exactly one place and
only when every live milestone is terminal. `cancel_unfunded` requires
`Created`, so the two cannot be confused.

- `close_escrow.rs::cannot_close_a_deal_that_is_still_running`
- `close_escrow.rs::cannot_close_an_unfunded_deal`
- `cancel_unfunded.rs::cannot_cancel_a_funded_escrow`
- the fuzz harness checks invariant 5 — `Completed` if and only if every
  milestone is terminal

### T14 — Acting before the escrow is funded

Every instruction that moves or commits money requires `Funded`, so a deal that
exists but holds nothing cannot be released, claimed, disputed or refunded.

- `release.rs::cannot_release_before_the_escrow_is_funded`
- `mark_delivered.rs::cannot_mark_delivery_before_the_escrow_is_funded`
- `open_dispute.rs::cannot_dispute_before_the_escrow_is_funded`
- `refund_expired.rs::fails_before_the_escrow_is_funded`
- `fund.rs::cannot_be_funded_twice`

### T15 — The buyer stalls forever

A buyer who neither releases nor disputes would hold a delivering seller's money
indefinitely.

After the review window the seller can claim a `Delivered` milestone without the
buyer. The buyer keeps the whole window to release part of it or dispute.

- `claim_after_review.rs::pays_the_seller_once_the_window_closes`
- `claim_after_review.rs::fails_inside_the_window`
- `claim_after_review.rs::a_zero_review_window_lets_the_seller_claim_at_once`
- `scenarios.rs::the_buyer_goes_quiet_and_the_seller_claims`

### T16 — The seller stalls forever

A seller who never ships would hold the buyer's money indefinitely.

After the deadline anyone can refund every `Pending` milestone to the buyer.

- `refund_expired.rs::returns_every_pending_milestone_to_the_buyer`
- `refund_expired.rs::fails_before_the_deadline`
- `scenarios.rs::the_seller_disappears_and_the_buyer_is_paid_back`

### T17 — Restarting the review window

A seller re-marking delivery could push the claim deadline around, or mark a
milestone delivered after the deadline to defeat a refund the buyer is owed.

`mark_delivered` accepts only a `Pending` milestone and refuses once the
deadline has passed.

- `mark_delivered.rs::cannot_mark_the_same_milestone_twice`
- `mark_delivered.rs::cannot_mark_delivery_after_the_deadline`
- `mark_delivered.rs::cannot_mark_a_disputed_milestone`

### T18 — Griefing the close with dust

Anyone can transfer tokens into the vault. If closing required an empty vault, a
stranger could strand the buyer's rent forever for the price of one token unit.

`VaultClosure` sweeps whatever is in the vault to the buyer and then closes it.
The surplus is not counted as `refunded`.

- `close_escrow.rs::sweeps_tokens_a_stranger_left_in_the_vault`
- `cancel_unfunded.rs::sweeps_tokens_a_stranger_left_in_the_vault`

### T19 — Freezing a whole deal with one objection

A dispute applies to one milestone. The others carry on.

- `open_dispute.rs::cannot_dispute_the_same_milestone_twice`
- `open_dispute.rs::a_partly_released_milestone_can_still_be_disputed`
- `scenarios.rs::eight_milestones_settle_one_by_one`

### T20 — Malformed terms at creation

Terms that do not add up, or that make the deal unusable, are cheaper to reject
at creation than to handle later.

- `create_escrow.rs::rejects_milestones_that_do_not_add_up_to_the_total`
- `create_escrow.rs::rejects_a_zero_milestone`
- `create_escrow.rs::rejects_no_milestones`
- `create_escrow.rs::rejects_more_than_eight_milestones`
- `create_escrow.rs::rejects_a_deadline_in_the_past`
- `create_escrow.rs::rejects_a_deadline_of_now`
- `create_escrow.rs::rejects_a_buyer_who_is_also_the_seller`

### T21 — Out-of-range milestone index

`index` is caller-supplied. `Escrow::milestone` and `milestone_mut` are
bounds-checked against `milestone_count`, not against the fixed array length, so
the unused tail of the array is unreachable.

- `release.rs::cannot_release_a_milestone_that_does_not_exist`
- `claim_after_review.rs::cannot_claim_a_milestone_that_does_not_exist`
- `mark_delivered.rs::cannot_mark_a_milestone_that_does_not_exist`
- `open_dispute.rs::cannot_dispute_a_milestone_that_does_not_exist`
- the fuzz harness generates indices past the milestone count on purpose

### T22 — Events lost to truncated logs

Not a fund-safety threat, but an indexer that silently misses a release cannot
be reconciled against the chain.

Events are emitted with `emit_cpi!`, so they live in the transaction's
instruction data rather than only in truncatable logs.

- covered structurally: every instruction carries `#[event_cpi]`, and the
  per-instruction tests assert the resulting state rather than log output

## Residual risks

Accepted, not mitigated:

1. **Program upgrade authority.** Whoever holds it can replace the program and
   therefore the rules over every live vault. Mitigation is operational — burn
   the authority or move it to a multisig — and belongs to deployment, not to
   this code. On the devnet deployment the authority is a plain single keypair,
   which is the weakest form of this risk and is accepted there; it is still
   open for mainnet. The on-chain bytecode is reproducible: it is built inside a
   pinned container, and the deployed program, the published release artefact
   and a build anyone runs themselves are byte-identical. It is also a
   registered verified build — the authority signed a PDA naming the repository
   and commit, and an independent builder rebuilt that commit and confirmed the
   match — so a reader can establish that the deployed rules are the ones in
   this source without trusting anyone here. That bounds what a *silent* swap
   can achieve: an authority who replaces the program invalidates the
   verification, which is detectable, but nothing stops them doing it.
2. **A dishonest arbiter.** Can award a disputed milestone entirely to either
   side. Bounded, not prevented: the money still cannot leave the two parties.
3. **Clock drift.** `deadline` and `review_window` depend on the validator
   clock, which can drift by a modest amount. Windows should not be set so tight
   that seconds matter.
4. **A seller who marks delivery and ships nothing.** Converts the deal into a
   dispute, which is the arbiter's business.
5. **Dust surplus is not refundable to its sender.** Tokens a stranger sends to
   the vault go to the buyer on close. This is a deliberate trade against the
   rent-stranding grief in T18.
