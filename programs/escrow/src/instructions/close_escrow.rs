use anchor_lang::prelude::*;
use anchor_spl::token_interface::{TokenAccount, TokenInterface};

use crate::constants::VAULT_SEED;
use crate::events::EscrowClosed;
use crate::state::{Escrow, EscrowStatus};
use crate::vault::close_vault;

#[event_cpi]
#[derive(Accounts)]
pub struct CloseEscrow<'info> {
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

/// Tidies up a finished deal and gives the buyer their rent back.
///
/// `close_vault` refuses to run while the vault holds anything, which is the
/// backstop behind the status check: even if a future change let the status go
/// to `Completed` early, the rent could not be swept with money still inside.
pub fn handler(ctx: Context<CloseEscrow>) -> Result<()> {
    let escrow = &ctx.accounts.escrow;
    escrow.require_status(EscrowStatus::Completed)?;

    close_vault(
        escrow,
        &ctx.accounts.vault,
        &ctx.accounts.buyer.to_account_info(),
        &ctx.accounts.token_program,
    )?;

    emit_cpi!(EscrowClosed {
        escrow: escrow.key(),
        released: escrow.released,
        refunded: escrow.refunded,
    });

    Ok(())
}
