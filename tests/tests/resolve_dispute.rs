//! `resolve_dispute`: the arbiter's only power.

use escrow::error::EscrowError;
use escrow::state::{EscrowStatus, MilestoneState};
use escrow_tests::{assert_anchor_error, assert_error, usdc, DealBuilder, World};

#[test]
fn splits_a_disputed_milestone_seventy_thirty() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.open_dispute(&mut world, 0).unwrap();

    deal.resolve(&mut world, 0, usdc(7_000)).unwrap();

    assert_eq!(world.balance(&deal.seller_token), usdc(7_000));
    assert_eq!(world.balance(&deal.buyer_token), usdc(3_000));

    let milestone = deal.milestone(&world, 0);
    assert_eq!(milestone.state, MilestoneState::Resolved);
    assert_eq!(milestone.released, usdc(7_000));
    assert_eq!(milestone.refunded, usdc(3_000));

    let state = deal.state(&world);
    assert_eq!(state.released, usdc(7_000));
    assert_eq!(state.refunded, usdc(3_000));
}

#[test]
fn can_award_everything_to_one_side() {
    let mut world = World::new();
    let deal = DealBuilder::new()
        .milestones(&[usdc(100), usdc(100)])
        .funded(&mut world);
    deal.open_dispute(&mut world, 0).unwrap();
    deal.resolve(&mut world, 0, usdc(100)).unwrap();
    assert_eq!(world.balance(&deal.seller_token), usdc(100));

    let instruction = deal.open_dispute_ix(&world.seller, 1);
    world.send(&[instruction]).unwrap();
    deal.resolve(&mut world, 1, 0).unwrap();
    assert_eq!(world.balance(&deal.buyer_token), usdc(100));

    assert_eq!(deal.state(&world).status, EscrowStatus::Completed);
}

#[test]
fn only_splits_what_the_milestone_has_left() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.release(&mut world, 0, usdc(4_000)).unwrap();
    deal.open_dispute(&mut world, 0).unwrap();

    deal.resolve(&mut world, 0, usdc(2_000)).unwrap();

    let milestone = deal.milestone(&world, 0);
    assert_eq!(milestone.released, usdc(6_000));
    assert_eq!(milestone.refunded, usdc(4_000));
    assert_eq!(world.balance(&deal.seller_token), usdc(6_000));
    assert_eq!(world.balance(&deal.buyer_token), usdc(4_000));
}

#[test]
fn rejects_a_split_bigger_than_the_milestone() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.open_dispute(&mut world, 0).unwrap();

    assert_error(
        deal.resolve(&mut world, 0, usdc(10_001)),
        EscrowError::AmountExceedsRemaining,
    );
}

#[test]
fn cannot_resolve_a_milestone_that_is_not_disputed() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);

    assert_error(
        deal.resolve(&mut world, 0, usdc(1)),
        EscrowError::InvalidMilestoneState,
    );
}

#[test]
fn cannot_resolve_the_same_dispute_twice() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.open_dispute(&mut world, 0).unwrap();
    deal.resolve(&mut world, 0, usdc(5_000)).unwrap();

    assert_error(
        deal.resolve(&mut world, 0, usdc(1)),
        EscrowError::InvalidMilestoneState,
    );
}

#[test]
fn the_arbiter_cannot_pay_themselves() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.open_dispute(&mut world, 0).unwrap();

    let arbiter_account = world.token_account(world.arbiter);

    // Once as the seller's side of the split, once as the buyer's.
    let as_seller = deal.resolve_ix(
        &world,
        &world.arbiter,
        &deal.buyer_token,
        &arbiter_account,
        0,
        usdc(10_000),
    );
    assert_error(world.send(&[as_seller]), EscrowError::InvalidDestination);

    let as_buyer = deal.resolve_ix(
        &world,
        &world.arbiter,
        &arbiter_account,
        &deal.seller_token,
        0,
        0,
    );
    assert_error(world.send(&[as_buyer]), EscrowError::InvalidDestination);

    assert_eq!(world.balance(&arbiter_account), 0);
    assert_eq!(world.balance(&deal.vault), deal.total);
}

#[test]
fn only_the_arbiter_can_resolve() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.open_dispute(&mut world, 0).unwrap();

    for impostor in [world.buyer, world.seller, world.outsider] {
        let instruction = deal.resolve_ix(
            &world,
            &impostor,
            &deal.buyer_token,
            &deal.seller_token,
            0,
            usdc(5_000),
        );
        assert_anchor_error(
            world.send(&[instruction]),
            anchor_lang::error::ErrorCode::ConstraintHasOne,
        );
    }
}

#[test]
fn rejects_destinations_on_another_mint() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.open_dispute(&mut world, 0).unwrap();

    let other_mint = world.new_mint();
    let wrong_token = world.token_account_on(other_mint, world.seller);

    let instruction = deal.resolve_ix(
        &world,
        &world.arbiter,
        &deal.buyer_token,
        &wrong_token,
        0,
        usdc(1_000),
    );
    assert_error(world.send(&[instruction]), EscrowError::InvalidDestination);
}

#[test]
fn a_resolved_dispute_can_still_be_resolved_after_the_deadline() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.open_dispute(&mut world, 0).unwrap();
    deal.warp_past_deadline(&mut world);

    // The deadline is about undelivered goods, not about the arbiter's clock.
    deal.resolve(&mut world, 0, usdc(5_000)).unwrap();
    assert_eq!(deal.milestone(&world, 0).state, MilestoneState::Resolved);
}
