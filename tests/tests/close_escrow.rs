//! `close_escrow`: tidying up and handing the rent back.

use escrow::error::EscrowError;
use escrow_tests::{assert_anchor_error, assert_error, usdc, DealBuilder, World};

fn settle_everything(world: &mut World, deal: &escrow_tests::Deal) {
    for (index, amount) in deal.amounts.clone().iter().enumerate() {
        deal.release(world, index as u8, *amount).unwrap();
    }
}

#[test]
fn closes_a_settled_deal_and_returns_the_rent() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    settle_everything(&mut world, &deal);
    let before = world.lamports(&world.buyer);

    deal.close(&mut world).unwrap();

    assert!(!world.account_exists(&deal.escrow));
    assert!(!world.account_exists(&deal.vault));
    assert!(world.lamports(&world.buyer) > before);
}

#[test]
fn cannot_close_a_deal_that_is_still_running() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.release(&mut world, 0, usdc(10_000)).unwrap();

    assert_error(deal.close(&mut world), EscrowError::InvalidStatus);
    assert!(world.account_exists(&deal.escrow));
}

#[test]
fn cannot_close_an_unfunded_deal() {
    let mut world = World::new();
    let deal = DealBuilder::new().create(&mut world);

    // That is what `cancel_unfunded` is for.
    assert_error(deal.close(&mut world), EscrowError::InvalidStatus);
}

#[test]
fn only_the_buyer_can_close() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    settle_everything(&mut world, &deal);

    for impostor in [world.seller, world.arbiter, world.outsider] {
        let instruction = deal.close_ix(&world, &impostor);
        assert_anchor_error(
            world.send(&[instruction]),
            anchor_lang::error::ErrorCode::ConstraintHasOne,
        );
    }
}

#[test]
fn sweeps_tokens_a_stranger_left_in_the_vault() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    settle_everything(&mut world, &deal);

    world.mint_to(deal.vault, usdc(3));
    deal.close(&mut world).unwrap();

    assert!(!world.account_exists(&deal.vault));
    assert_eq!(world.balance(&deal.buyer_token), usdc(3));
}

#[test]
fn a_closed_escrow_address_cannot_be_reused() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    settle_everything(&mut world, &deal);
    deal.close(&mut world).unwrap();

    // Anchor zeroes the discriminator on close, so any instruction pointed at
    // the dead address fails to deserialise it.
    assert!(deal.release(&mut world, 0, usdc(1)).is_err());
    assert!(deal.close(&mut world).is_err());
}

#[test]
fn closes_after_a_refund() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    deal.warp_past_deadline(&mut world);
    deal.refund(&mut world).unwrap();

    deal.close(&mut world).unwrap();
    assert!(!world.account_exists(&deal.escrow));
}

#[test]
fn closes_after_a_dispute_was_resolved() {
    let mut world = World::new();
    let deal = DealBuilder::new()
        .milestones(&[usdc(1_000)])
        .funded(&mut world);
    deal.open_dispute(&mut world, 0).unwrap();
    deal.resolve(&mut world, 0, usdc(700)).unwrap();

    deal.close(&mut world).unwrap();
    assert!(!world.account_exists(&deal.escrow));
    assert_eq!(world.balance(&deal.seller_token), usdc(700));
    assert_eq!(world.balance(&deal.buyer_token), usdc(300));
}
