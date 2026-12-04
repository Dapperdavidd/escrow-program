use anchor_lang::prelude::*;
use anchor_spl::token_interface::{Mint, TokenAccount, TokenInterface};

use crate::constants::VAULT_SEED;
use crate::events::EscrowClosed;
use crate::state::{Escrow, EscrowStatus};
use crate::vault::VaultClosure;

#[event_cpi]
#[derive(Accounts)]
pub struct CloseEscrow<'info> {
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

    /// Takes any surplus left in the vault. See [`VaultClosure`].
    #[account(mut)]
    pub buyer_token_account: InterfaceAccount<'info, TokenAccount>,

    pub mint: InterfaceAccount<'info, Mint>,
    pub token_program: Interface<'info, TokenInterface>,
}

/// Tidies up a finished deal and gives the buyer their rent back.
///
/// Only the status is checked here, because `Completed` is written in exactly
/// one place and only when every milestone has reached a terminal state.
pub fn handler(ctx: Context<CloseEscrow>) -> Result<()> {
    ctx.accounts
        .escrow
        .require_status(EscrowStatus::Completed)?;

    let escrow_key = ctx.accounts.escrow.key();
    let released = ctx.accounts.escrow.released;
    let refunded = ctx.accounts.escrow.refunded;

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
        released,
        refunded,
    });

    Ok(())
}
