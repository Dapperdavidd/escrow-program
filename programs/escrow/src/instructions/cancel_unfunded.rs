use anchor_lang::prelude::*;
use anchor_spl::token_interface::{TokenAccount, TokenInterface};

use crate::constants::VAULT_SEED;
use crate::events::EscrowClosed;
use crate::state::{Escrow, EscrowStatus};
use crate::vault::close_vault;

#[event_cpi]
#[derive(Accounts)]
pub struct CancelUnfunded<'info> {
    #[account(mut)]
    pub buyer: Signer<'info>,

    #[account(mut, has_one = buyer, close = buyer)]
    pub escrow: Account<'info, Escrow>,

    #[account(
        mut,
        seeds = [VAULT_SEED, escrow.key().as_ref()],
        bump = escrow.vault_bump,
    )]
    pub vault: InterfaceAccount<'info, TokenAccount>,

    pub token_program: Interface<'info, TokenInterface>,
}

/// Backs out of a deal the buyer never funded.
///
/// Separate from `close_escrow` because the two have different preconditions: a
/// deal that never started has no settled milestones to check, and folding both
/// into one instruction would mean a status check that accepts either end of
/// the lifecycle.
pub fn handler(ctx: Context<CancelUnfunded>) -> Result<()> {
    let escrow = &ctx.accounts.escrow;
    escrow.require_status(EscrowStatus::Created)?;

    close_vault(
        escrow,
        &ctx.accounts.vault,
        &ctx.accounts.buyer.to_account_info(),
        &ctx.accounts.token_program,
    )?;

    emit_cpi!(EscrowClosed {
        escrow: escrow.key(),
        released: 0,
        refunded: 0,
    });

    Ok(())
}
