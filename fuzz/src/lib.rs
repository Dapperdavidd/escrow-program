//! Random instruction sequences against the real program.
//!
//! The per-instruction tests say "this input produces that error". This says
//! something stronger and vaguer: whatever order you call these instructions
//! in, with whatever amounts, at whatever time, the five invariants in
//! [`escrow_tests::Invariants`] still hold.
//!
//! Most generated operations are rejected by the program, and that is fine. A
//! rejection is a pass: the point is that nothing the generator can come up
//! with leaves the escrow in a state the invariants do not allow. What would
//! fail the test is an operation that *succeeds* and breaks one.

use escrow_tests::{Deal, DealBuilder, Invariants, World};
use proptest::prelude::*;

/// Longest sequence a single case will try.
const MAX_OPERATIONS: usize = 24;

const DAY: i64 = 24 * 60 * 60;

/// One generated call. Amounts are percentages rather than absolute figures, so
/// the generator does not need to know the deal: a percentage over 100 is how
/// over-release attempts get produced.
#[derive(Clone, Debug)]
pub enum Operation {
    MarkDelivered {
        index: u8,
    },
    Release {
        index: u8,
        percent: u8,
    },
    ClaimAfterReview {
        index: u8,
    },
    OpenDispute {
        index: u8,
        by_seller: bool,
    },
    ResolveDispute {
        index: u8,
        seller_percent: u8,
    },
    RefundExpired,
    CloseEscrow,
    /// Moves the clock on, which is what makes the review window and the
    /// deadline reachable in a random walk.
    Warp {
        seconds: i64,
    },
}

fn operation() -> impl Strategy<Value = Operation> {
    // Indices run past the milestone count on purpose, so out-of-range calls
    // get generated too.
    let index = 0u8..10;
    // Weighted towards the instructions that move money.
    prop_oneof![
        3 => index.clone().prop_map(|index| Operation::MarkDelivered { index }),
        6 => (index.clone(), 0u8..=120).prop_map(|(index, percent)| Operation::Release {
            index,
            percent
        }),
        3 => index.clone().prop_map(|index| Operation::ClaimAfterReview { index }),
        3 => (index.clone(), any::<bool>()).prop_map(|(index, by_seller)| {
            Operation::OpenDispute { index, by_seller }
        }),
        3 => (index, 0u8..=120).prop_map(|(index, seller_percent)| Operation::ResolveDispute {
            index,
            seller_percent
        }),
        2 => Just(Operation::RefundExpired),
        1 => Just(Operation::CloseEscrow),
        3 => prop_oneof![
            Just(1i64),
            Just(DAY),
            Just(8 * DAY),
            Just(31 * DAY),
        ]
        .prop_map(|seconds| Operation::Warp { seconds }),
    ]
}

/// A whole generated case: the deal to open and the calls to make against it.
#[derive(Clone, Debug)]
pub struct Plan {
    pub amounts: Vec<u64>,
    pub review_window: u32,
    pub days_to_deadline: i64,
    pub operations: Vec<Operation>,
}

pub fn plan() -> impl Strategy<Value = Plan> {
    (
        prop::collection::vec(1u64..1_000_000, 1..=8),
        prop_oneof![Just(0u32), Just(DAY as u32), Just(7 * DAY as u32)],
        1i64..60,
        prop::collection::vec(operation(), 1..=MAX_OPERATIONS),
    )
        .prop_map(
            |(amounts, review_window, days_to_deadline, operations)| Plan {
                amounts,
                review_window,
                days_to_deadline,
                operations,
            },
        )
}

/// Opens the deal, runs the sequence, and checks the invariants after each
/// step. Returns the broken invariant, if any.
pub fn run(plan: &Plan) -> Result<(), String> {
    let mut world = World::new();
    let deal = DealBuilder::new()
        .milestones(&plan.amounts)
        .review_window(plan.review_window)
        .deadline_in(plan.days_to_deadline * DAY)
        .funded(&mut world);

    let mut invariants = Invariants::new();
    invariants.check(&world, &deal)?;

    for operation in &plan.operations {
        apply(&mut world, &deal, operation);
        invariants
            .check(&world, &deal)
            .map_err(|reason| format!("{reason}\nafter {operation:?}"))?;
    }

    Ok(())
}

/// Runs one operation and throws the result away.
///
/// Nothing is asserted here. Whether the program accepts or rejects a call is
/// the business of the per-instruction tests; this harness only cares what
/// state it leaves behind.
fn apply(world: &mut World, deal: &Deal, operation: &Operation) {
    match *operation {
        Operation::MarkDelivered { index } => {
            let instruction =
                deal.mark_delivered_ix(&world.seller, index, [index.wrapping_add(1); 32]);
            let _ = world.send(&[instruction]);
        }
        Operation::Release { index, percent } => {
            let amount = portion(deal, index, percent);
            let instruction =
                deal.release_ix(world, &world.buyer, &deal.seller_token, index, amount);
            let _ = world.send(&[instruction]);
        }
        Operation::ClaimAfterReview { index } => {
            let instruction = deal.claim_ix(world, &world.seller, &deal.seller_token, index);
            let _ = world.send(&[instruction]);
        }
        Operation::OpenDispute { index, by_seller } => {
            let party = if by_seller { world.seller } else { world.buyer };
            let instruction = deal.open_dispute_ix(&party, index);
            let _ = world.send(&[instruction]);
        }
        Operation::ResolveDispute {
            index,
            seller_percent,
        } => {
            let seller_amount = portion(deal, index, seller_percent);
            let instruction = deal.resolve_ix(
                world,
                &world.arbiter,
                &deal.buyer_token,
                &deal.seller_token,
                index,
                seller_amount,
            );
            let _ = world.send(&[instruction]);
        }
        Operation::RefundExpired => {
            let instruction = deal.refund_ix(world, &deal.buyer_token);
            let _ = world.send(&[instruction]);
        }
        Operation::CloseEscrow => {
            let instruction = deal.close_ix(world, &world.buyer);
            let _ = world.send(&[instruction]);
        }
        Operation::Warp { seconds } => world.warp(seconds),
    }
}

/// Turns a percentage into an amount against a milestone, so the generator can
/// produce part-payments, exact payments and over-payments without knowing the
/// figures.
fn portion(deal: &Deal, index: u8, percent: u8) -> u64 {
    let amount = deal
        .amounts
        .get(usize::from(index))
        .copied()
        .unwrap_or(1_000);
    amount.saturating_mul(u64::from(percent)) / 100
}
