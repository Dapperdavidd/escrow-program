use anchor_lang::prelude::*;
use anchor_spl::token_interface::{Mint, TokenAccount, TokenInterface};

use crate::constants::VAULT_SEED;
use crate::error::EscrowError;
use crate::events::MilestoneReleased;
use crate::state::{Escrow, EscrowStatus, MilestoneState};
use crate::vault::{require_party_account, Payout};

#[event_cpi]
#[derive(Accounts)]
pub struct ClaimAfterReview<'info> {
    pub seller: Signer<'info>,

    #[account(mut, has_one = seller, has_one = mint)]
    pub escrow: Box<Account<'info, Escrow>>,

    #[account(
        mut,
        seeds = [VAULT_SEED, escrow.key().as_ref()],
        bump = escrow.vault_bump,
    )]
    pub vault: InterfaceAccount<'info, TokenAccount>,

    #[account(mut)]
    pub seller_token_account: InterfaceAccount<'info, TokenAccount>,

    pub mint: InterfaceAccount<'info, Mint>,
    pub token_program: Interface<'info, TokenInterface>,
}

/// The seller takes what is left of a delivered milestone once the buyer's
/// review window has run out.
///
/// Without this a buyer could stall forever by neither releasing nor disputing.
/// The buyer still has the whole window to release part of it or raise a
/// dispute, and a dispute moves the milestone out of `Delivered` so this path
/// closes.
pub fn handler(ctx: Context<ClaimAfterReview>, index: u8) -> Result<()> {
    let now = Clock::get()?.unix_timestamp;
    let escrow = &ctx.accounts.escrow;
    escrow.require_status(EscrowStatus::Funded)?;
    require_party_account(
        &ctx.accounts.seller_token_account,
        &escrow.seller,
        &escrow.mint,
    )?;

    let milestone = escrow.milestone(index)?;
    require!(
        milestone.state == MilestoneState::Delivered,
        EscrowError::InvalidMilestoneState
    );

    let claimable_at = milestone
        .delivered_at
        .checked_add(escrow.review_window)
        .ok_or(error!(EscrowError::MathOverflow))?;
    require!(now >= claimable_at, EscrowError::ReviewWindowOpen);

    let amount = milestone.remaining()?;

    Payout {
        escrow,
        vault: &ctx.accounts.vault,
        mint: &ctx.accounts.mint,
        token_program: &ctx.accounts.token_program,
    }
    .send(&ctx.accounts.seller_token_account, amount)?;

    let escrow = &mut ctx.accounts.escrow;
    escrow.milestone_mut(index)?.credit_seller(amount)?;
    escrow.record_release(amount)?;
    escrow.settle_if_finished();

    emit_cpi!(MilestoneReleased {
        escrow: escrow.key(),
        milestone: index,
        amount,
        partial: false,
    });

    Ok(())
}
