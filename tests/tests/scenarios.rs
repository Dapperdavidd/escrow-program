//! End-to-end walks through the deals the program was built for.
//!
//! Each one is a user story from the specification, played out from an empty
//! chain to a closed escrow, with the five invariants checked after every
//! instruction.

use escrow::state::{EscrowStatus, MilestoneState};
use escrow_tests::{usdc, Deal, DealBuilder, Invariants, World};

/// Runs one instruction and checks the invariants after it, so a scenario that
/// breaks an invariant halfway through fails at the step that broke it.
macro_rules! step {
    ($invariants:expr, $world:expr, $deal:expr, $call:expr) => {{
        $call.unwrap();
        if let Err(reason) = $invariants.check(&$world, &$deal) {
            panic!("{reason}");
        }
    }};
}

fn set_up(world: &mut World) -> (Deal, Invariants) {
    let deal = DealBuilder::new()
        .milestones(&[usdc(10_000), usdc(8_000), usdc(7_000)])
        .funded(world);
    (deal, Invariants::new())
}

#[test]
fn a_deal_where_everything_goes_right() {
    // 25,000 USDC across three milestones. The seller ships each batch, the
    // buyer checks it and pays, and the deal closes.
    let mut world = World::new();
    let (deal, mut invariants) = set_up(&mut world);

    for (index, amount) in [usdc(10_000), usdc(8_000), usdc(7_000)].iter().enumerate() {
        let index = index as u8;
        step!(
            invariants,
            world,
            deal,
            deal.mark_delivered(&mut world, index)
        );
        step!(
            invariants,
            world,
            deal,
            deal.release(&mut world, index, *amount)
        );
    }

    assert_eq!(world.balance(&deal.seller_token), usdc(25_000));
    assert_eq!(deal.state(&world).status, EscrowStatus::Completed);

    step!(invariants, world, deal, deal.close(&mut world));
    assert!(!world.account_exists(&deal.escrow));
}

#[test]
fn only_part_of_a_shipment_arrives() {
    // The buyer releases 6,000 of a 10,000 milestone, then settles the rest
    // when the remainder turns up.
    let mut world = World::new();
    let (deal, mut invariants) = set_up(&mut world);

    step!(invariants, world, deal, deal.mark_delivered(&mut world, 0));
    step!(
        invariants,
        world,
        deal,
        deal.release(&mut world, 0, usdc(6_000))
    );

    assert_eq!(deal.milestone(&world, 0).state, MilestoneState::Delivered);
    assert_eq!(world.balance(&deal.seller_token), usdc(6_000));

    step!(
        invariants,
        world,
        deal,
        deal.release(&mut world, 0, usdc(4_000))
    );
    assert_eq!(deal.milestone(&world, 0).state, MilestoneState::Released);
}

#[test]
fn the_buyer_goes_quiet_and_the_seller_claims() {
    // A silent buyer must not be able to stall the seller for ever.
    let mut world = World::new();
    let (deal, mut invariants) = set_up(&mut world);

    step!(invariants, world, deal, deal.mark_delivered(&mut world, 0));
    deal.warp_past_review(&mut world);
    step!(invariants, world, deal, deal.claim(&mut world, 0));

    assert_eq!(world.balance(&deal.seller_token), usdc(10_000));
    assert_eq!(deal.milestone(&world, 0).state, MilestoneState::Released);
}

#[test]
fn the_two_sides_disagree_and_the_arbiter_splits_it() {
    // Seventy per cent to the seller, thirty back to the buyer.
    let mut world = World::new();
    let (deal, mut invariants) = set_up(&mut world);

    step!(invariants, world, deal, deal.mark_delivered(&mut world, 0));
    step!(invariants, world, deal, deal.open_dispute(&mut world, 0));
    step!(
        invariants,
        world,
        deal,
        deal.resolve(&mut world, 0, usdc(7_000))
    );

    assert_eq!(world.balance(&deal.seller_token), usdc(7_000));
    assert_eq!(world.balance(&deal.buyer_token), usdc(3_000));
    assert_eq!(deal.milestone(&world, 0).state, MilestoneState::Resolved);

    // The rest of the deal was never frozen by the argument.
    assert_eq!(deal.milestone(&world, 1).state, MilestoneState::Pending);
}

#[test]
fn the_seller_disappears_and_the_buyer_is_paid_back() {
    let mut world = World::new();
    let (deal, mut invariants) = set_up(&mut world);

    deal.warp_past_deadline(&mut world);
    step!(invariants, world, deal, deal.refund(&mut world));

    assert_eq!(world.balance(&deal.buyer_token), usdc(25_000));
    assert_eq!(deal.state(&world).status, EscrowStatus::Completed);

    step!(invariants, world, deal, deal.close(&mut world));
}

#[test]
fn one_deal_that_ends_every_way_it_can() {
    // Four milestones, one down each exit: released, claimed after review,
    // split by the arbiter, and refunded at the deadline.
    let mut world = World::new();
    let deal = DealBuilder::new()
        .milestones(&[usdc(1_000), usdc(2_000), usdc(3_000), usdc(4_000)])
        .funded(&mut world);
    let mut invariants = Invariants::new();

    // Milestone 0: delivered and paid.
    step!(invariants, world, deal, deal.mark_delivered(&mut world, 0));
    step!(
        invariants,
        world,
        deal,
        deal.release(&mut world, 0, usdc(1_000))
    );

    // Milestone 1: delivered, buyer says nothing, seller claims.
    step!(invariants, world, deal, deal.mark_delivered(&mut world, 1));
    deal.warp_past_review(&mut world);
    step!(invariants, world, deal, deal.claim(&mut world, 1));

    // Milestone 2: argued over and split down the middle.
    step!(invariants, world, deal, deal.open_dispute(&mut world, 2));
    step!(
        invariants,
        world,
        deal,
        deal.resolve(&mut world, 2, usdc(1_500))
    );

    // Milestone 3: never delivered, refunded once the deadline passes.
    deal.warp_past_deadline(&mut world);
    step!(invariants, world, deal, deal.refund(&mut world));

    let state = deal.state(&world);
    assert_eq!(state.status, EscrowStatus::Completed);
    assert_eq!(state.released, usdc(1_000) + usdc(2_000) + usdc(1_500));
    assert_eq!(state.refunded, usdc(1_500) + usdc(4_000));

    assert_eq!(world.balance(&deal.seller_token), usdc(4_500));
    assert_eq!(world.balance(&deal.buyer_token), usdc(5_500));
    assert_eq!(world.balance(&deal.vault), 0);

    step!(invariants, world, deal, deal.close(&mut world));
    assert!(!world.account_exists(&deal.escrow));
    assert!(!world.account_exists(&deal.vault));
}

#[test]
fn a_deal_that_never_starts() {
    let mut world = World::new();
    let deal = DealBuilder::new().create(&mut world);
    let mut invariants = Invariants::new();

    step!(invariants, world, deal, deal.cancel(&mut world));
    assert!(!world.account_exists(&deal.escrow));
    assert_eq!(world.balance(&deal.buyer_token), deal.total);
}

#[test]
fn eight_milestones_settle_one_by_one() {
    let mut world = World::new();
    let deal = DealBuilder::new()
        .milestones(&[usdc(250); 8])
        .funded(&mut world);
    let mut invariants = Invariants::new();

    for index in 0..8u8 {
        step!(
            invariants,
            world,
            deal,
            deal.mark_delivered(&mut world, index)
        );
        step!(
            invariants,
            world,
            deal,
            deal.release(&mut world, index, usdc(250))
        );
    }

    assert_eq!(deal.state(&world).status, EscrowStatus::Completed);
    assert_eq!(world.balance(&deal.seller_token), usdc(2_000));
}
