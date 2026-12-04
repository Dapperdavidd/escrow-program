//! `claim_after_review`: the seller's way past a buyer who has gone quiet.

use escrow::error::EscrowError;
use escrow::state::MilestoneState;
use escrow_tests::{assert_anchor_error, assert_error, usdc, DealBuilder, World};

#[test]
fn pays_the_seller_once_the_window_closes() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.mark_delivered(&mut world, 0).unwrap();
    deal.warp_past_review(&mut world);

    deal.claim(&mut world, 0).unwrap();

    assert_eq!(world.balance(&deal.seller_token), usdc(10_000));
    assert_eq!(deal.milestone(&world, 0).state, MilestoneState::Released);
}

#[test]
fn fails_inside_the_window() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.mark_delivered(&mut world, 0).unwrap();

    assert_error(deal.claim(&mut world, 0), EscrowError::ReviewWindowOpen);

    // Still inside the window one second before it closes.
    world.warp(deal.review_window - 1);
    assert_error(deal.claim(&mut world, 0), EscrowError::ReviewWindowOpen);

    world.warp(1);
    deal.claim(&mut world, 0).unwrap();
}

#[test]
fn only_claims_what_the_buyer_has_not_already_paid() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.mark_delivered(&mut world, 0).unwrap();
    deal.release(&mut world, 0, usdc(6_000)).unwrap();
    deal.warp_past_review(&mut world);

    deal.claim(&mut world, 0).unwrap();

    assert_eq!(world.balance(&deal.seller_token), usdc(10_000));
    assert_eq!(deal.milestone(&world, 0).released, usdc(10_000));
}

#[test]
fn cannot_claim_a_milestone_that_was_never_delivered() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.warp_past_review(&mut world);

    assert_error(
        deal.claim(&mut world, 0),
        EscrowError::InvalidMilestoneState,
    );
}

#[test]
fn a_dispute_closes_the_claim_route() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.mark_delivered(&mut world, 0).unwrap();
    deal.open_dispute(&mut world, 0).unwrap();
    deal.warp_past_review(&mut world);

    assert_error(
        deal.claim(&mut world, 0),
        EscrowError::InvalidMilestoneState,
    );
}

#[test]
fn cannot_claim_a_milestone_that_does_not_exist() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);

    let instruction = deal.claim_ix(&world, &world.seller, &deal.seller_token, 9);
    assert_error(
        world.send(&[instruction]),
        EscrowError::InvalidMilestoneIndex,
    );
}

#[test]
fn refuses_to_pay_anyone_but_the_seller() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.mark_delivered(&mut world, 0).unwrap();
    deal.warp_past_review(&mut world);

    let elsewhere = world.token_account(world.outsider);
    let instruction = deal.claim_ix(&world, &world.seller, &elsewhere, 0);
    assert_error(world.send(&[instruction]), EscrowError::InvalidDestination);
}

#[test]
fn only_the_seller_can_claim() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.mark_delivered(&mut world, 0).unwrap();
    deal.warp_past_review(&mut world);

    for impostor in [world.buyer, world.arbiter, world.outsider] {
        let instruction = deal.claim_ix(&world, &impostor, &deal.seller_token, 0);
        assert_anchor_error(
            world.send(&[instruction]),
            anchor_lang::error::ErrorCode::ConstraintHasOne,
        );
    }
}

#[test]
fn a_zero_review_window_lets_the_seller_claim_at_once() {
    let mut world = World::new();
    let deal = DealBuilder::new().review_window(0).funded(&mut world);
    deal.mark_delivered(&mut world, 0).unwrap();

    deal.claim(&mut world, 0).unwrap();
    assert_eq!(world.balance(&deal.seller_token), usdc(10_000));
}
