//! `refund_expired`: the buyer's way out when the seller never delivers.

use escrow::error::EscrowError;
use escrow::state::{EscrowStatus, MilestoneState};
use escrow_tests::{assert_error, substitute, usdc, DealBuilder, World};

#[test]
fn returns_every_pending_milestone_to_the_buyer() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.warp_past_deadline(&mut world);

    deal.refund(&mut world).unwrap();

    assert_eq!(world.balance(&deal.buyer_token), deal.total);
    assert_eq!(world.balance(&deal.vault), 0);

    let state = deal.state(&world);
    assert_eq!(state.refunded, deal.total);
    assert_eq!(state.status, EscrowStatus::Completed);
    for index in 0..deal.milestone_count() {
        assert_eq!(
            deal.milestone(&world, index).state,
            MilestoneState::Refunded
        );
    }
}

#[test]
fn anyone_can_trigger_it() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.warp_past_deadline(&mut world);

    // The instruction takes no authority account at all, so a keeper bot that
    // has never heard of this deal can still get the buyer paid back.
    let keeper = world.new_wallet();
    let _ = keeper;
    let instruction = deal.refund_ix(&world, &deal.buyer_token);
    world.send(&[instruction]).unwrap();

    assert_eq!(world.balance(&deal.buyer_token), deal.total);
}

#[test]
fn leaves_delivered_and_disputed_milestones_alone() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.mark_delivered(&mut world, 0).unwrap();
    deal.open_dispute(&mut world, 1).unwrap();
    deal.warp_past_deadline(&mut world);

    deal.refund(&mut world).unwrap();

    // Only the third milestone was still pending.
    assert_eq!(world.balance(&deal.buyer_token), usdc(7_000));
    assert_eq!(deal.milestone(&world, 0).state, MilestoneState::Delivered);
    assert_eq!(deal.milestone(&world, 1).state, MilestoneState::Disputed);
    assert_eq!(deal.milestone(&world, 2).state, MilestoneState::Refunded);
    assert_eq!(deal.state(&world).status, EscrowStatus::Funded);
}

#[test]
fn refunds_only_what_the_buyer_has_not_already_released() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.release(&mut world, 0, usdc(4_000)).unwrap();
    deal.warp_past_deadline(&mut world);

    deal.refund(&mut world).unwrap();

    assert_eq!(world.balance(&deal.seller_token), usdc(4_000));
    assert_eq!(world.balance(&deal.buyer_token), usdc(21_000));
    assert_eq!(world.balance(&deal.vault), 0);
}

#[test]
fn fails_before_the_deadline() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);

    assert_error(deal.refund(&mut world), EscrowError::DeadlineNotReached);

    // Still too early one second before.
    world.warp(deal.seconds_to_deadline);
    assert_error(deal.refund(&mut world), EscrowError::DeadlineNotReached);

    world.warp(1);
    deal.refund(&mut world).unwrap();
}

#[test]
fn fails_when_nothing_is_pending() {
    let mut world = World::new();
    let deal = DealBuilder::new()
        .milestones(&[usdc(500)])
        .funded(&mut world);
    deal.mark_delivered(&mut world, 0).unwrap();
    deal.warp_past_deadline(&mut world);

    // Delivered, so not refundable, and nothing else is left to refund.
    assert_error(deal.refund(&mut world), EscrowError::InvalidMilestoneState);
}

#[test]
fn cannot_be_run_twice() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.warp_past_deadline(&mut world);
    deal.refund(&mut world).unwrap();

    // The first refund settled every milestone, which completed the escrow.
    assert_error(deal.refund(&mut world), EscrowError::InvalidStatus);
}

#[test]
fn fails_before_the_escrow_is_funded() {
    let mut world = World::new();
    let deal = DealBuilder::new().create(&mut world);
    deal.warp_past_deadline(&mut world);

    assert_error(deal.refund(&mut world), EscrowError::InvalidStatus);
}

#[test]
fn refuses_to_pay_anyone_but_the_buyer() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.warp_past_deadline(&mut world);

    for stranger in [world.seller, world.arbiter, world.outsider] {
        let destination = world.token_account(stranger);
        let instruction = deal.refund_ix(&world, &destination);
        assert_error(world.send(&[instruction]), EscrowError::InvalidDestination);
    }

    assert_eq!(world.balance(&deal.vault), deal.total);
}

#[test]
fn rejects_a_vault_that_is_not_the_escrow_pda() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.warp_past_deadline(&mut world);

    let rogue_vault = world.token_account(world.outsider);
    let mut instruction = deal.refund_ix(&world, &deal.buyer_token);
    substitute(&mut instruction, &deal.vault, rogue_vault);

    assert!(world.send(&[instruction]).is_err());
    assert_eq!(world.balance(&deal.vault), deal.total);
}
