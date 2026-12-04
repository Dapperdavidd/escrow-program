//! `create_escrow`: the checks that decide whether a deal can exist at all.

use anchor_lang::prelude::Pubkey;
use escrow::error::EscrowError;
use escrow::state::{EscrowStatus, MilestoneState};
use escrow_tests::{assert_error, usdc, DealBuilder, World};

#[test]
fn stores_the_terms_the_buyer_asked_for() {
    let mut world = World::new();
    let before = world.now();
    let deal = DealBuilder::new()
        .milestones(&[usdc(10_000), usdc(8_000), usdc(7_000)])
        .create(&mut world);

    let state = deal.state(&world);
    assert_eq!(state.version, 1);
    assert_eq!(state.buyer, world.buyer);
    assert_eq!(state.seller, world.seller);
    assert_eq!(state.arbiter, world.arbiter);
    assert_eq!(state.mint, world.mint);
    assert_eq!(state.escrow_id, deal.escrow_id);
    assert_eq!(state.total, usdc(25_000));
    assert_eq!(state.released, 0);
    assert_eq!(state.refunded, 0);
    assert_eq!(state.status, EscrowStatus::Created);
    assert_eq!(state.milestone_count, 3);
    assert!(state.created_at >= before);
    assert_eq!(state.review_window, 7 * 24 * 60 * 60);

    for (index, amount) in [usdc(10_000), usdc(8_000), usdc(7_000)].iter().enumerate() {
        let milestone = state.milestones[index];
        assert_eq!(milestone.amount, *amount);
        assert_eq!(milestone.released, 0);
        assert_eq!(milestone.refunded, 0);
        assert_eq!(milestone.state, MilestoneState::Pending);
        assert_eq!(milestone.evidence_hash, [0u8; 32]);
    }

    // The unused tail of the array stays zeroed.
    assert_eq!(state.milestones[3].amount, 0);
}

#[test]
fn creates_an_empty_vault_owned_by_the_escrow() {
    let mut world = World::new();
    let deal = DealBuilder::new().create(&mut world);

    assert_eq!(world.balance(&deal.vault), 0);
    assert!(world.account_exists(&deal.vault));
}

#[test]
fn one_buyer_can_run_several_deals() {
    let mut world = World::new();
    let first = DealBuilder::new().escrow_id(1).create(&mut world);
    let second = DealBuilder::new().escrow_id(2).create(&mut world);

    assert_ne!(first.escrow, second.escrow);
    assert_eq!(first.state(&world).escrow_id, 1);
    assert_eq!(second.state(&world).escrow_id, 2);
}

#[test]
fn accepts_the_smallest_and_largest_milestone_counts() {
    let mut world = World::new();
    let single = DealBuilder::new()
        .escrow_id(1)
        .milestones(&[usdc(100)])
        .create(&mut world);
    assert_eq!(single.state(&world).milestone_count, 1);

    let eight = DealBuilder::new()
        .escrow_id(2)
        .milestones(&[usdc(10); 8])
        .create(&mut world);
    assert_eq!(eight.state(&world).milestone_count, 8);
}

#[test]
fn rejects_no_milestones() {
    let mut world = World::new();
    let instruction = DealBuilder::new().milestones(&[]).create_ix(&world);
    assert_error(
        world.send(&[instruction]),
        EscrowError::InvalidMilestoneCount,
    );
}

#[test]
fn rejects_more_than_eight_milestones() {
    let mut world = World::new();
    let instruction = DealBuilder::new()
        .milestones(&[usdc(10); 9])
        .create_ix(&world);
    assert_error(
        world.send(&[instruction]),
        EscrowError::InvalidMilestoneCount,
    );
}

#[test]
fn rejects_a_zero_milestone() {
    let mut world = World::new();
    let instruction = DealBuilder::new()
        .milestones(&[usdc(100), 0])
        .create_ix(&world);
    assert_error(world.send(&[instruction]), EscrowError::ZeroAmount);
}

#[test]
fn rejects_milestones_that_do_not_add_up_to_the_total() {
    let mut world = World::new();
    let instruction = DealBuilder::new()
        .milestones(&[usdc(100), usdc(200)])
        .stated_total(usdc(999))
        .create_ix(&world);
    assert_error(world.send(&[instruction]), EscrowError::AmountMismatch);
}

#[test]
fn rejects_a_deadline_in_the_past() {
    let mut world = World::new();
    let instruction = DealBuilder::new().deadline_in(-1).create_ix(&world);
    assert_error(world.send(&[instruction]), EscrowError::DeadlineInPast);
}

#[test]
fn rejects_a_deadline_of_now() {
    let mut world = World::new();
    let instruction = DealBuilder::new().deadline_in(0).create_ix(&world);
    assert_error(world.send(&[instruction]), EscrowError::DeadlineInPast);
}

#[test]
fn rejects_a_buyer_who_is_also_the_seller() {
    let mut world = World::new();
    let buyer = world.buyer;
    let instruction = DealBuilder::new().seller(buyer).create_ix(&world);
    assert_error(world.send(&[instruction]), EscrowError::DuplicateParty);
}

#[test]
fn rejects_a_buyer_who_is_also_the_arbiter() {
    let mut world = World::new();
    let buyer = world.buyer;
    let instruction = DealBuilder::new().arbiter(buyer).create_ix(&world);
    assert_error(world.send(&[instruction]), EscrowError::DuplicateParty);
}

#[test]
fn rejects_a_seller_who_is_also_the_arbiter() {
    let mut world = World::new();
    let seller = world.seller;
    let instruction = DealBuilder::new().arbiter(seller).create_ix(&world);
    assert_error(world.send(&[instruction]), EscrowError::DuplicateParty);
}

#[test]
fn rejects_milestones_whose_sum_overflows() {
    let mut world = World::new();
    let instruction = DealBuilder::new()
        .milestones(&[u64::MAX, u64::MAX])
        .stated_total(u64::MAX)
        .create_ix(&world);
    assert_error(world.send(&[instruction]), EscrowError::MathOverflow);
}

#[test]
fn an_escrow_id_can_only_be_used_once() {
    let mut world = World::new();
    DealBuilder::new().escrow_id(7).create(&mut world);

    // The second attempt hits the same PDA, so the runtime refuses to
    // initialise an account that already exists.
    let instruction = DealBuilder::new().escrow_id(7).create_ix(&world);
    assert!(world.send(&[instruction]).is_err());
}

#[test]
fn rejects_an_escrow_account_at_the_wrong_address() {
    let mut world = World::new();
    let mut instruction = DealBuilder::new().create_ix(&world);
    let real_escrow = escrow_tests::deal::escrow_address(&world.buyer, 1);
    escrow_tests::substitute(&mut instruction, &real_escrow, Pubkey::new_unique());

    assert!(world.send(&[instruction]).is_err());
}
