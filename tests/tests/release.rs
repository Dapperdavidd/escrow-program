//! `release`: the buyer paying out a milestone, in full or in part.

use escrow::error::EscrowError;
use escrow::state::{EscrowStatus, MilestoneState};
use escrow_tests::{assert_anchor_error, assert_error, substitute, usdc, DealBuilder, World};

#[test]
fn pays_a_delivered_milestone_in_full() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.mark_delivered(&mut world, 0).unwrap();

    deal.release(&mut world, 0, usdc(10_000)).unwrap();

    assert_eq!(world.balance(&deal.seller_token), usdc(10_000));
    assert_eq!(world.balance(&deal.vault), usdc(15_000));

    let milestone = deal.milestone(&world, 0);
    assert_eq!(milestone.state, MilestoneState::Released);
    assert_eq!(milestone.released, usdc(10_000));
    assert_eq!(deal.state(&world).released, usdc(10_000));
}

#[test]
fn pays_part_of_a_milestone_and_leaves_the_rest() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.mark_delivered(&mut world, 0).unwrap();

    deal.release(&mut world, 0, usdc(6_000)).unwrap();

    let milestone = deal.milestone(&world, 0);
    assert_eq!(milestone.state, MilestoneState::Delivered);
    assert_eq!(milestone.released, usdc(6_000));
    assert_eq!(world.balance(&deal.seller_token), usdc(6_000));

    // Paying the rest settles it.
    deal.release(&mut world, 0, usdc(4_000)).unwrap();
    assert_eq!(deal.milestone(&world, 0).state, MilestoneState::Released);
}

#[test]
fn releases_in_many_small_steps() {
    let mut world = World::new();
    let deal = DealBuilder::new()
        .milestones(&[usdc(100)])
        .funded(&mut world);

    for _ in 0..4 {
        deal.release(&mut world, 0, usdc(25)).unwrap();
    }

    assert_eq!(world.balance(&deal.seller_token), usdc(100));
    assert_eq!(world.balance(&deal.vault), 0);
    assert_eq!(deal.state(&world).status, EscrowStatus::Completed);
}

#[test]
fn can_pay_a_deposit_before_any_delivery() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);

    // A pending milestone can be released early, which is how a buyer pays a
    // deposit so the seller can start production.
    deal.release(&mut world, 0, usdc(10_000)).unwrap();

    assert_eq!(deal.milestone(&world, 0).state, MilestoneState::Released);
}

#[test]
fn rejects_more_than_the_milestone_has_left() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.release(&mut world, 0, usdc(9_000)).unwrap();

    assert_error(
        deal.release(&mut world, 0, usdc(1_001)),
        EscrowError::AmountExceedsRemaining,
    );
}

#[test]
fn rejects_a_release_of_zero() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);

    assert_error(deal.release(&mut world, 0, 0), EscrowError::ZeroAmount);
}

#[test]
fn cannot_release_a_settled_milestone_again() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.release(&mut world, 0, usdc(10_000)).unwrap();

    assert_error(
        deal.release(&mut world, 0, usdc(1)),
        EscrowError::InvalidMilestoneState,
    );
}

#[test]
fn cannot_release_a_disputed_milestone() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.open_dispute(&mut world, 0).unwrap();

    assert_error(
        deal.release(&mut world, 0, usdc(1)),
        EscrowError::InvalidMilestoneState,
    );
}

#[test]
fn cannot_release_before_the_escrow_is_funded() {
    let mut world = World::new();
    let deal = DealBuilder::new().create(&mut world);

    assert_error(
        deal.release(&mut world, 0, usdc(1)),
        EscrowError::InvalidStatus,
    );
}

#[test]
fn cannot_release_a_milestone_that_does_not_exist() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);

    let instruction = deal.release_ix(&world, &world.buyer, &deal.seller_token, 5, usdc(1));
    assert_error(
        world.send(&[instruction]),
        EscrowError::InvalidMilestoneIndex,
    );
}

#[test]
fn refuses_to_pay_anyone_but_the_seller() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);

    for stranger in [world.buyer, world.arbiter, world.outsider] {
        let destination = world.token_account(stranger);
        let instruction = deal.release_ix(&world, &world.buyer, &destination, 0, usdc(1_000));
        assert_error(world.send(&[instruction]), EscrowError::InvalidDestination);
    }

    assert_eq!(world.balance(&deal.vault), deal.total);
}

#[test]
fn refuses_a_seller_account_on_another_mint() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);

    let other_mint = world.new_mint();
    let wrong_token = world.token_account_on(other_mint, world.seller);

    let instruction = deal.release_ix(&world, &world.buyer, &wrong_token, 0, usdc(1_000));
    assert_error(world.send(&[instruction]), EscrowError::InvalidDestination);
}

#[test]
fn only_the_buyer_can_release() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);

    for impostor in [world.seller, world.arbiter, world.outsider] {
        let instruction = deal.release_ix(&world, &impostor, &deal.seller_token, 0, usdc(1_000));
        assert_anchor_error(
            world.send(&[instruction]),
            anchor_lang::error::ErrorCode::ConstraintHasOne,
        );
    }
}

#[test]
fn rejects_a_vault_that_is_not_the_escrow_pda() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);

    let rogue_vault = world.token_account(world.outsider);
    world.mint_to(rogue_vault, usdc(1_000));

    let mut instruction = deal.release_ix(&world, &world.buyer, &deal.seller_token, 0, usdc(1_000));
    substitute(&mut instruction, &deal.vault, rogue_vault);

    assert!(world.send(&[instruction]).is_err());
    assert_eq!(world.balance(&rogue_vault), usdc(1_000));
}

#[test]
fn completes_the_escrow_once_every_milestone_is_paid() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);

    for (index, amount) in deal.amounts.clone().iter().enumerate() {
        deal.release(&mut world, index as u8, *amount).unwrap();
    }

    assert_eq!(deal.state(&world).status, EscrowStatus::Completed);
    assert_eq!(world.balance(&deal.vault), 0);
    assert_eq!(world.balance(&deal.seller_token), deal.total);
}
