use anchor_lang::prelude::*;
use anchor_spl::token_interface::{Mint, TokenAccount, TokenInterface};

use crate::constants::VAULT_SEED;
use crate::events::EscrowClosed;
use crate::state::{Escrow, EscrowStatus};
use crate::vault::VaultClosure;

#[event_cpi]
#[derive(Accounts)]
pub struct CancelUnfunded<'info> {
    #[account(mut)]
    pub buyer: Signer<'info>,

    #[account(mut, has_one = buyer, has_one = mint, close = buyer)]
    pub escrow: Box<Account<'info, Escrow>>,

    #[account(
        mut,
        seeds = [VAULT_SEED, escrow.key().as_ref()],
        bump = escrow.vault_bump,
    )]
    pub vault: InterfaceAccount<'info, TokenAccount>,

    #[account(mut)]
    pub buyer_token_account: InterfaceAccount<'info, TokenAccount>,

    pub mint: InterfaceAccount<'info, Mint>,
    pub token_program: Interface<'info, TokenInterface>,
}

/// Backs out of a deal the buyer never funded.
///
/// Kept separate from `close_escrow` because the two have different
/// preconditions. Folding them together would mean one status check that
/// accepts either end of the lifecycle, which is exactly the kind of loose
/// check that lets an escrow be closed halfway through.
pub fn handler(ctx: Context<CancelUnfunded>) -> Result<()> {
    ctx.accounts.escrow.require_status(EscrowStatus::Created)?;

    let escrow_key = ctx.accounts.escrow.key();

    VaultClosure {
        escrow: &ctx.accounts.escrow,
        vault: &mut ctx.accounts.vault,
        mint: &ctx.accounts.mint,
        token_program: &ctx.accounts.token_program,
        buyer_token_account: &ctx.accounts.buyer_token_account,
        rent_destination: ctx.accounts.buyer.to_account_info(),
    }
    .run()?;

    emit_cpi!(EscrowClosed {
        escrow: escrow_key,
        released: 0,
        refunded: 0,
    });

    Ok(())
}
