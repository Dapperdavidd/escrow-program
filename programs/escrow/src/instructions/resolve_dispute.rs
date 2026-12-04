use anchor_lang::prelude::*;
use anchor_spl::token_interface::{Mint, TokenAccount, TokenInterface};

use crate::constants::VAULT_SEED;
use crate::error::EscrowError;
use crate::events::DisputeResolved;
use crate::state::{Escrow, EscrowStatus, MilestoneState};
use crate::vault::{require_party_account, Payout};

#[event_cpi]
#[derive(Accounts)]
pub struct ResolveDispute<'info> {
    pub arbiter: Signer<'info>,

    #[account(mut, has_one = arbiter, has_one = buyer, has_one = seller, has_one = mint)]
    pub escrow: Box<Account<'info, Escrow>>,

    #[account(
        mut,
        seeds = [VAULT_SEED, escrow.key().as_ref()],
        bump = escrow.vault_bump,
    )]
    pub vault: InterfaceAccount<'info, TokenAccount>,

    /// CHECK: Only its address is used, tied to the pinned value by `has_one`.
    pub buyer: UncheckedAccount<'info>,

    /// CHECK: Only its address is used, tied to the pinned value by `has_one`.
    pub seller: UncheckedAccount<'info>,

    #[account(mut)]
    pub buyer_token_account: InterfaceAccount<'info, TokenAccount>,

    #[account(mut)]
    pub seller_token_account: InterfaceAccount<'info, TokenAccount>,

    pub mint: InterfaceAccount<'info, Mint>,
    pub token_program: Interface<'info, TokenInterface>,
}

/// The arbiter splits a disputed milestone.
///
/// The arbiter chooses the split and nothing else. Both destinations are
/// checked against the buyer and seller pinned at creation, so an arbiter who
/// passes their own token account gets `InvalidDestination` rather than the
/// money.
pub fn handler(ctx: Context<ResolveDispute>, index: u8, seller_amount: u64) -> Result<()> {
    let escrow = &ctx.accounts.escrow;
    escrow.require_status(EscrowStatus::Funded)?;

    require_party_account(
        &ctx.accounts.seller_token_account,
        &escrow.seller,
        &escrow.mint,
    )?;
    require_party_account(
        &ctx.accounts.buyer_token_account,
        &escrow.buyer,
        &escrow.mint,
    )?;

    let milestone = escrow.milestone(index)?;
    require!(
        milestone.state == MilestoneState::Disputed,
        EscrowError::InvalidMilestoneState
    );

    let remaining = milestone.remaining()?;
    require!(
        seller_amount <= remaining,
        EscrowError::AmountExceedsRemaining
    );
    let buyer_amount = remaining - seller_amount;

    let payout = Payout {
        escrow,
        vault: &ctx.accounts.vault,
        mint: &ctx.accounts.mint,
        token_program: &ctx.accounts.token_program,
    };
    if seller_amount > 0 {
        payout.send(&ctx.accounts.seller_token_account, seller_amount)?;
    }
    if buyer_amount > 0 {
        payout.send(&ctx.accounts.buyer_token_account, buyer_amount)?;
    }

    let escrow = &mut ctx.accounts.escrow;
    {
        let milestone = escrow.milestone_mut(index)?;
        milestone.credit_seller(seller_amount)?;
        milestone.credit_buyer(buyer_amount)?;
        // A resolved milestone is terminal whichever way the split went, so it
        // is marked here rather than inside `credit_seller`.
        milestone.state = MilestoneState::Resolved;
    }
    escrow.record_release(seller_amount)?;
    escrow.record_refund(buyer_amount)?;
    escrow.settle_if_finished();

    emit_cpi!(DisputeResolved {
        escrow: escrow.key(),
        milestone: index,
        seller_amount,
        buyer_amount,
    });

    Ok(())
}
