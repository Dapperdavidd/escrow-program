use anchor_lang::prelude::*;
use anchor_spl::token_interface::{Mint, TokenAccount, TokenInterface};

use crate::constants::VAULT_SEED;
use crate::error::EscrowError;
use crate::events::MilestoneRefunded;
use crate::state::{Escrow, EscrowStatus, MilestoneState};
use crate::vault::{require_party_account, Payout};

#[event_cpi]
#[derive(Accounts)]
pub struct RefundExpired<'info> {
    #[account(mut, has_one = buyer, has_one = mint)]
    pub escrow: Box<Account<'info, Escrow>>,

    #[account(
        mut,
        seeds = [VAULT_SEED, escrow.key().as_ref()],
        bump = escrow.vault_bump,
    )]
    pub vault: InterfaceAccount<'info, TokenAccount>,

    /// CHECK: Only its address is used, tied to the pinned value by `has_one`.
    pub buyer: UncheckedAccount<'info>,

    #[account(mut)]
    pub buyer_token_account: InterfaceAccount<'info, TokenAccount>,

    pub mint: InterfaceAccount<'info, Mint>,
    pub token_program: Interface<'info, TokenInterface>,
}

/// Returns every undelivered milestone to the buyer once the deadline passes.
///
/// Note the account list: there is no signer here beyond whoever pays the fee.
/// The money can only go to the buyer's own token account, so letting anyone
/// trigger it costs nothing and means a buyer who has lost their keys, or who
/// simply is not watching, still gets paid back by a keeper bot.
///
/// Delivered and disputed milestones are left alone. The seller has done
/// something on those, so they belong to the review window or the arbiter, not
/// to a blanket refund.
pub fn handler(ctx: Context<RefundExpired>) -> Result<()> {
    let now = Clock::get()?.unix_timestamp;
    let escrow = &ctx.accounts.escrow;
    escrow.require_status(EscrowStatus::Funded)?;
    require!(now > escrow.deadline, EscrowError::DeadlineNotReached);
    require_party_account(
        &ctx.accounts.buyer_token_account,
        &escrow.buyer,
        &escrow.mint,
    )?;

    // Collect first, then pay once. One transfer for the whole refund keeps the
    // compute cost flat whether there is one pending milestone or eight.
    let mut refunds: Vec<(u8, u64)> = Vec::new();
    let mut total: u64 = 0;
    for (index, milestone) in escrow.live_milestones().iter().enumerate() {
        if milestone.state == MilestoneState::Pending {
            let amount = milestone.remaining()?;
            total = total
                .checked_add(amount)
                .ok_or(error!(EscrowError::MathOverflow))?;
            refunds.push((index as u8, amount));
        }
    }
    require!(!refunds.is_empty(), EscrowError::InvalidMilestoneState);

    if total > 0 {
        Payout {
            escrow,
            vault: &ctx.accounts.vault,
            mint: &ctx.accounts.mint,
            token_program: &ctx.accounts.token_program,
        }
        .send(&ctx.accounts.buyer_token_account, total)?;
    }

    let escrow = &mut ctx.accounts.escrow;
    for &(index, amount) in &refunds {
        let milestone = escrow.milestone_mut(index)?;
        milestone.credit_buyer(amount)?;
        milestone.state = MilestoneState::Refunded;
    }
    escrow.record_refund(total)?;
    escrow.settle_if_finished();

    let escrow_key = escrow.key();
    for &(index, amount) in &refunds {
        emit_cpi!(MilestoneRefunded {
            escrow: escrow_key,
            milestone: index,
            amount,
        });
    }

    Ok(())
}
