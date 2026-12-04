//! `fund`: moving the total into the vault.

use escrow::error::EscrowError;
use escrow::state::EscrowStatus;
use escrow_tests::{assert_error, substitute, usdc, DealBuilder, World};

#[test]
fn moves_the_whole_total_into_the_vault() {
    let mut world = World::new();
    let deal = DealBuilder::new().create(&mut world);

    deal.fund(&mut world).unwrap();

    assert_eq!(world.balance(&deal.vault), deal.total);
    assert_eq!(world.balance(&deal.buyer_token), 0);
    assert_eq!(deal.state(&world).status, EscrowStatus::Funded);
}

#[test]
fn cannot_be_funded_twice() {
    let mut world = World::new();
    let deal = DealBuilder::new().create(&mut world);
    deal.fund(&mut world).unwrap();

    world.mint_to(deal.buyer_token, deal.total);
    assert_error(deal.fund(&mut world), EscrowError::InvalidStatus);
}

#[test]
fn fails_when_the_buyer_cannot_cover_the_total() {
    let mut world = World::new();
    let deal = DealBuilder::new().create(&mut world);

    // Burn the buyer's balance by paying it to a stranger.
    let elsewhere = world.token_account(world.outsider);
    let drain = anchor_spl::token_2022::spl_token_2022::instruction::transfer_checked(
        &world.token_program,
        &deal.buyer_token,
        &world.mint,
        &elsewhere,
        &world.buyer,
        &[],
        deal.total,
        escrow_tests::DECIMALS,
    )
    .unwrap();
    world.send(&[drain]).unwrap();

    assert!(deal.fund(&mut world).is_err());
    assert_eq!(deal.state(&world).status, EscrowStatus::Created);
}

#[test]
fn rejects_a_source_account_the_buyer_does_not_own() {
    let mut world = World::new();
    let deal = DealBuilder::new().create(&mut world);

    let stranger_account = world.token_account(world.outsider);
    world.mint_to(stranger_account, deal.total);

    let instruction = deal.fund_ix(&world, &world.buyer, &stranger_account);
    assert_error(world.send(&[instruction]), EscrowError::InvalidDestination);
}

#[test]
fn rejects_a_source_account_on_another_mint() {
    let mut world = World::new();
    let deal = DealBuilder::new().create(&mut world);

    // The buyer owns this one, but it holds a different token.
    let other_mint = world.new_mint();
    let wrong_token = world.token_account_on(other_mint, world.buyer);
    world.mint_to(wrong_token, deal.total);

    let instruction = deal.fund_ix(&world, &world.buyer, &wrong_token);
    assert_error(world.send(&[instruction]), EscrowError::InvalidDestination);
}

#[test]
fn rejects_a_vault_that_is_not_the_escrow_pda() {
    let mut world = World::new();
    let deal = DealBuilder::new().create(&mut world);

    let rogue_vault = world.token_account(world.outsider);
    let mut instruction = deal.fund_ix(&world, &world.buyer, &deal.buyer_token);
    substitute(&mut instruction, &deal.vault, rogue_vault);

    assert!(world.send(&[instruction]).is_err());
    assert_eq!(world.balance(&rogue_vault), 0);
}

#[test]
fn funds_a_single_milestone_deal() {
    let mut world = World::new();
    let deal = DealBuilder::new()
        .milestones(&[usdc(500)])
        .funded(&mut world);

    assert_eq!(world.balance(&deal.vault), usdc(500));
}
