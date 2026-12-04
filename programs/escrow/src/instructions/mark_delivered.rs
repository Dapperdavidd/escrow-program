use anchor_lang::prelude::*;

use crate::error::EscrowError;
use crate::events::DeliveryMarked;
use crate::state::{Escrow, EscrowStatus, MilestoneState};

#[event_cpi]
#[derive(Accounts)]
pub struct MarkDelivered<'info> {
    pub seller: Signer<'info>,

    #[account(mut, has_one = seller)]
    pub escrow: Box<Account<'info, Escrow>>,
}

/// The seller records that a milestone shipped, with the hash of whatever
/// paperwork proves it. The program never looks at the document; it only
/// anchors the hash on chain and starts the buyer's review window.
pub fn handler(ctx: Context<MarkDelivered>, index: u8, evidence_hash: [u8; 32]) -> Result<()> {
    let now = Clock::get()?.unix_timestamp;
    let escrow = &mut ctx.accounts.escrow;
    escrow.require_status(EscrowStatus::Funded)?;

    // Past the deadline the buyer is entitled to a refund, so a late delivery
    // cannot start a fresh review window.
    require!(now < escrow.deadline, EscrowError::DeadlinePassed);

    let milestone = escrow.milestone_mut(index)?;
    require!(
        milestone.state == MilestoneState::Pending,
        EscrowError::InvalidMilestoneState
    );

    milestone.state = MilestoneState::Delivered;
    milestone.evidence_hash = evidence_hash;
    milestone.delivered_at = now;

    emit_cpi!(DeliveryMarked {
        escrow: escrow.key(),
        milestone: index,
        evidence_hash,
        delivered_at: now,
    });

    Ok(())
}
