//! Which mints the program is willing to escrow.
//!
//! A Token-2022 mint authority can bolt on behaviour that quietly breaks what
//! the vault promises, so the program works from an allowlist and refuses
//! anything it does not recognise.

use escrow::error::EscrowError;
use escrow_tests::{assert_error, usdc, DealBuilder, MintExtension, World};

#[test]
fn accepts_the_original_spl_token_program() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);
    assert_eq!(world.balance(&deal.vault), deal.total);
}

#[test]
fn accepts_a_plain_token_2022_mint() {
    let mut world = World::new_token_2022(&[]);
    let deal = DealBuilder::new().funded(&mut world);

    assert_eq!(world.balance(&deal.vault), deal.total);

    // And the whole lifecycle still works over Token-2022.
    deal.mark_delivered(&mut world, 0).unwrap();
    deal.release(&mut world, 0, usdc(10_000)).unwrap();
    assert_eq!(world.balance(&deal.seller_token), usdc(10_000));
}

#[test]
fn accepts_an_extension_that_cannot_touch_a_balance() {
    // A metadata pointer says where to find a name and a logo. It cannot move
    // tokens or block a transfer, so there is no reason to refuse it.
    let mut world = World::new_token_2022(&[MintExtension::MetadataPointer]);
    let deal = DealBuilder::new().funded(&mut world);
    assert_eq!(world.balance(&deal.vault), deal.total);
}

#[test]
fn refuses_a_transfer_fee_mint() {
    // A fee means less arrives than was sent, so the vault would never hold
    // what the escrow says it holds.
    let mut world = World::new_token_2022(&[MintExtension::TransferFee]);
    let instruction = DealBuilder::new().create_ix(&world);
    assert_error(world.send(&[instruction]), EscrowError::UnsupportedMint);
}

#[test]
fn refuses_a_transfer_hook_mint() {
    // A hook is third-party code on the payout path, which the mint authority
    // can change after the deal is signed.
    let mut world = World::new_token_2022(&[MintExtension::TransferHook]);
    let instruction = DealBuilder::new().create_ix(&world);
    assert_error(world.send(&[instruction]), EscrowError::UnsupportedMint);
}

#[test]
fn refuses_a_permanent_delegate_mint() {
    // The worst of the three: a permanent delegate can move tokens straight
    // out of the vault without going through this program at all.
    let mut world = World::new_token_2022(&[MintExtension::PermanentDelegate]);
    let instruction = DealBuilder::new().create_ix(&world);
    assert_error(world.send(&[instruction]), EscrowError::UnsupportedMint);
}

#[test]
fn one_allowed_extension_does_not_excuse_a_refused_one() {
    let mut world =
        World::new_token_2022(&[MintExtension::MetadataPointer, MintExtension::TransferFee]);
    let instruction = DealBuilder::new().create_ix(&world);
    assert_error(world.send(&[instruction]), EscrowError::UnsupportedMint);
}

#[test]
fn an_escrow_cannot_be_settled_with_another_mint() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);

    // The mint is pinned at creation, so handing a later instruction a
    // different one fails the `has_one` check rather than moving the wrong
    // token.
    let other_mint = world.new_mint();
    let mut instruction = deal.release_ix(&world, &world.buyer, &deal.seller_token, 0, usdc(1));
    escrow_tests::substitute(&mut instruction, &world.mint, other_mint);

    assert!(world.send(&[instruction]).is_err());
    assert_eq!(world.balance(&deal.vault), deal.total);
}
