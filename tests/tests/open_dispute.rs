//! `open_dispute`: freezing one milestone for the arbiter.

use escrow::error::EscrowError;
use escrow::state::MilestoneState;
use escrow_tests::{assert_error, usdc, DealBuilder, World};

#[test]
fn the_buyer_can_freeze_a_pending_milestone() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);

    deal.open_dispute(&mut world, 1).unwrap();

    assert_eq!(deal.milestone(&world, 1).state, MilestoneState::Disputed);
    // The other milestones carry on as normal, which is the point of disputing
    // one milestone rather than the whole deal.
    assert_eq!(deal.milestone(&world, 0).state, MilestoneState::Pending);
    deal.release(&mut world, 0, usdc(10_000)).unwrap();
}

#[test]
fn the_seller_can_freeze_a_delivered_milestone() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.mark_delivered(&mut world, 0).unwrap();

    let instruction = deal.open_dispute_ix(&world.seller, 0);
    world.send(&[instruction]).unwrap();

    assert_eq!(deal.milestone(&world, 0).state, MilestoneState::Disputed);
}

#[test]
fn a_partly_released_milestone_can_still_be_disputed() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.release(&mut world, 0, usdc(4_000)).unwrap();

    deal.open_dispute(&mut world, 0).unwrap();

    let milestone = deal.milestone(&world, 0);
    assert_eq!(milestone.state, MilestoneState::Disputed);
    assert_eq!(milestone.released, usdc(4_000));
}

#[test]
fn cannot_dispute_the_same_milestone_twice() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.open_dispute(&mut world, 0).unwrap();

    assert_error(
        deal.open_dispute(&mut world, 0),
        EscrowError::AlreadyDisputed,
    );
}

#[test]
fn cannot_dispute_a_settled_milestone() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.release(&mut world, 0, usdc(10_000)).unwrap();

    assert_error(
        deal.open_dispute(&mut world, 0),
        EscrowError::InvalidMilestoneState,
    );
}

#[test]
fn cannot_dispute_before_the_escrow_is_funded() {
    let mut world = World::new();
    let deal = DealBuilder::new().create(&mut world);

    assert_error(deal.open_dispute(&mut world, 0), EscrowError::InvalidStatus);
}

#[test]
fn cannot_dispute_a_milestone_that_does_not_exist() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);

    let instruction = deal.open_dispute_ix(&world.buyer, 8);
    assert_error(
        world.send(&[instruction]),
        EscrowError::InvalidMilestoneIndex,
    );
}

#[test]
fn neither_the_arbiter_nor_a_stranger_can_open_a_dispute() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);

    for impostor in [world.arbiter, world.outsider] {
        let instruction = deal.open_dispute_ix(&impostor, 0);
        assert_error(world.send(&[instruction]), EscrowError::Unauthorized);
    }
}

#[test]
fn a_dispute_can_still_be_opened_after_the_deadline() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.mark_delivered(&mut world, 0).unwrap();
    deal.warp_past_deadline(&mut world);

    // A delivered milestone is not refundable, so the parties need to be able
    // to argue about it however late it is.
    deal.open_dispute(&mut world, 0).unwrap();
    assert_eq!(deal.milestone(&world, 0).state, MilestoneState::Disputed);
}
