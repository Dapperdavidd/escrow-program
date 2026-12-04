use anchor_lang::prelude::*;
use anchor_spl::token_interface::{
    transfer_checked, Mint, TokenAccount, TokenInterface, TransferChecked,
};

use crate::constants::VAULT_SEED;
use crate::events::EscrowFunded;
use crate::state::{Escrow, EscrowStatus};
use crate::vault::require_party_account;

#[event_cpi]
#[derive(Accounts)]
pub struct Fund<'info> {
    pub buyer: Signer<'info>,

    #[account(mut, has_one = buyer, has_one = mint)]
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

pub fn handler(ctx: Context<Fund>) -> Result<()> {
    let escrow = &ctx.accounts.escrow;
    escrow.require_status(EscrowStatus::Created)?;
    require_party_account(
        &ctx.accounts.buyer_token_account,
        &escrow.buyer,
        &escrow.mint,
    )?;

    let amount = escrow.total;

    // The buyer signs this one, so no PDA seeds are needed.
    transfer_checked(
        CpiContext::new(
            ctx.accounts.token_program.key(),
            TransferChecked {
                from: ctx.accounts.buyer_token_account.to_account_info(),
                mint: ctx.accounts.mint.to_account_info(),
                to: ctx.accounts.vault.to_account_info(),
                authority: ctx.accounts.buyer.to_account_info(),
            },
        ),
        amount,
        ctx.accounts.mint.decimals,
    )?;

    let escrow = &mut ctx.accounts.escrow;
    escrow.status = EscrowStatus::Funded;

    emit_cpi!(EscrowFunded {
        escrow: escrow.key(),
        amount,
    });

    Ok(())
}
