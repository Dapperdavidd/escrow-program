use anchor_lang::prelude::*;
use anchor_spl::token_interface::{Mint, TokenAccount, TokenInterface};

use crate::constants::VAULT_SEED;
use crate::error::EscrowError;
use crate::events::MilestoneReleased;
use crate::state::{Escrow, EscrowStatus, MilestoneState};
use crate::vault::{require_party_account, Payout};

#[event_cpi]
#[derive(Accounts)]
pub struct Release<'info> {
    pub buyer: Signer<'info>,

    #[account(mut, has_one = buyer, has_one = seller, has_one = mint)]
    pub escrow: Box<Account<'info, Escrow>>,

    #[account(
        mut,
        seeds = [VAULT_SEED, escrow.key().as_ref()],
        bump = escrow.vault_bump,
    )]
    pub vault: InterfaceAccount<'info, TokenAccount>,

    /// CHECK: Only its address is used, and `has_one = seller` ties it to the
    /// address pinned at creation.
    pub seller: UncheckedAccount<'info>,

    #[account(mut)]
    pub seller_token_account: InterfaceAccount<'info, TokenAccount>,

    pub mint: InterfaceAccount<'info, Mint>,
    pub token_program: Interface<'info, TokenInterface>,
}

/// The buyer pays out all or part of a milestone.
///
/// Partial amounts are allowed because half a shipment is a real outcome: the
/// milestone stays `Delivered` and keeps its balance until the rest is settled.
/// A `Pending` milestone can be released too, which is how a buyer pays a
/// deposit up front.
pub fn handler(ctx: Context<Release>, index: u8, amount: u64) -> Result<()> {
    require!(amount > 0, EscrowError::ZeroAmount);

    let escrow = &ctx.accounts.escrow;
    escrow.require_status(EscrowStatus::Funded)?;
    require_party_account(
        &ctx.accounts.seller_token_account,
        &escrow.seller,
        &escrow.mint,
    )?;

    let milestone = escrow.milestone(index)?;
    require!(
        matches!(
            milestone.state,
            MilestoneState::Pending | MilestoneState::Delivered
        ),
        EscrowError::InvalidMilestoneState
    );
    require!(
        amount <= milestone.remaining()?,
        EscrowError::AmountExceedsRemaining
    );

    Payout {
        escrow,
        vault: &ctx.accounts.vault,
        mint: &ctx.accounts.mint,
        token_program: &ctx.accounts.token_program,
    }
    .send(&ctx.accounts.seller_token_account, amount)?;

    let escrow = &mut ctx.accounts.escrow;
    let settled = escrow.milestone_mut(index)?.credit_seller(amount)?;
    escrow.record_release(amount)?;
    escrow.settle_if_finished();

    emit_cpi!(MilestoneReleased {
        escrow: escrow.key(),
        milestone: index,
        amount,
        partial: !settled,
    });

    Ok(())
}
