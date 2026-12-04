//! `mark_delivered`: the seller's claim that a milestone shipped.

use escrow::error::EscrowError;
use escrow::state::MilestoneState;
use escrow_tests::{assert_anchor_error, assert_error, DealBuilder, World};

fn hash(byte: u8) -> [u8; 32] {
    [byte; 32]
}

#[test]
fn records_the_evidence_hash_and_the_time() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    let at = world.now();

    deal.mark_delivered(&mut world, 1).unwrap();

    let milestone = deal.milestone(&world, 1);
    assert_eq!(milestone.state, MilestoneState::Delivered);
    assert_eq!(
        milestone.evidence_hash,
        escrow_tests::deal::evidence_hash(1)
    );
    assert!(milestone.delivered_at >= at);

    // Only the named milestone moves.
    assert_eq!(deal.milestone(&world, 0).state, MilestoneState::Pending);
    assert_eq!(deal.milestone(&world, 2).state, MilestoneState::Pending);
}

#[test]
fn cannot_mark_the_same_milestone_twice() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.mark_delivered(&mut world, 0).unwrap();

    assert_error(
        deal.mark_delivered(&mut world, 0),
        EscrowError::InvalidMilestoneState,
    );
}

#[test]
fn cannot_mark_a_milestone_that_does_not_exist() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);

    let instruction = deal.mark_delivered_ix(&world.seller, 3, hash(1));
    assert_error(
        world.send(&[instruction]),
        EscrowError::InvalidMilestoneIndex,
    );
}

#[test]
fn cannot_mark_delivery_after_the_deadline() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.warp_past_deadline(&mut world);

    assert_error(
        deal.mark_delivered(&mut world, 0),
        EscrowError::DeadlinePassed,
    );
}

#[test]
fn cannot_mark_delivery_before_the_escrow_is_funded() {
    let mut world = World::new();
    let deal = DealBuilder::new().create(&mut world);

    assert_error(
        deal.mark_delivered(&mut world, 0),
        EscrowError::InvalidStatus,
    );
}

#[test]
fn cannot_mark_a_disputed_milestone() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.open_dispute(&mut world, 0).unwrap();

    assert_error(
        deal.mark_delivered(&mut world, 0),
        EscrowError::InvalidMilestoneState,
    );
}

#[test]
fn only_the_seller_can_mark_delivery() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);

    for impostor in [world.buyer, world.arbiter, world.outsider] {
        let instruction = deal.mark_delivered_ix(&impostor, 0, hash(9));
        assert_anchor_error(
            world.send(&[instruction]),
            anchor_lang::error::ErrorCode::ConstraintHasOne,
        );
    }
}
