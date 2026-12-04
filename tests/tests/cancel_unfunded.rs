//! `cancel_unfunded`: backing out before any money moved.

use escrow::error::EscrowError;
use escrow_tests::{assert_anchor_error, assert_error, DealBuilder, World};

#[test]
fn closes_the_escrow_and_returns_the_rent() {
    let mut world = World::new();
    let deal = DealBuilder::new().create(&mut world);
    let before = world.lamports(&world.buyer);

    deal.cancel(&mut world).unwrap();

    assert!(!world.account_exists(&deal.escrow));
    assert!(!world.account_exists(&deal.vault));
    assert!(world.lamports(&world.buyer) > before);
}

#[test]
fn cannot_cancel_a_funded_escrow() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);

    assert_error(deal.cancel(&mut world), EscrowError::InvalidStatus);
    assert_eq!(world.balance(&deal.vault), deal.total);
}

#[test]
fn only_the_buyer_can_cancel() {
    let mut world = World::new();
    let deal = DealBuilder::new().create(&mut world);

    let instruction = deal.cancel_ix(&world, &world.seller);
    assert_anchor_error(
        world.send(&[instruction]),
        anchor_lang::error::ErrorCode::ConstraintHasOne,
    );
}

#[test]
fn sweeps_tokens_a_stranger_left_in_the_vault() {
    let mut world = World::new();
    let deal = DealBuilder::new().create(&mut world);

    // Anyone can send tokens to a token account. Without the sweep this would
    // leave the escrow impossible to close.
    world.mint_to(deal.vault, 1);
    assert_eq!(world.balance(&deal.vault), 1);

    deal.cancel(&mut world).unwrap();

    assert!(!world.account_exists(&deal.vault));
    assert_eq!(world.balance(&deal.buyer_token), deal.total + 1);
}
