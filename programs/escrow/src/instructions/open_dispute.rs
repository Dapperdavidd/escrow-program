use anchor_lang::prelude::*;

use crate::error::EscrowError;
use crate::events::DisputeOpened;
use crate::state::{Escrow, EscrowStatus, MilestoneState};

#[event_cpi]
#[derive(Accounts)]
pub struct OpenDispute<'info> {
    /// Either the buyer or the seller. This is the one instruction with two
    /// valid signers, so the role check lives in the handler rather than in a
    /// `has_one` constraint.
    pub party: Signer<'info>,

    #[account(mut)]
    pub escrow: Box<Account<'info, Escrow>>,
}

/// Freezes a single milestone until the arbiter rules on it.
///
/// A dispute is deliberately narrow: it stops this milestone and nothing else,
/// so a buyer cannot freeze a whole deal by objecting to one shipment.
pub fn handler(ctx: Context<OpenDispute>, index: u8) -> Result<()> {
    let escrow = &mut ctx.accounts.escrow;
    escrow.require_status(EscrowStatus::Funded)?;

    let party = ctx.accounts.party.key();
    require!(
        party == escrow.buyer || party == escrow.seller,
        EscrowError::Unauthorized
    );

    let milestone = escrow.milestone_mut(index)?;
    require!(
        milestone.state != MilestoneState::Disputed,
        EscrowError::AlreadyDisputed
    );
    require!(
        matches!(
            milestone.state,
            MilestoneState::Pending | MilestoneState::Delivered
        ),
        EscrowError::InvalidMilestoneState
    );

    milestone.state = MilestoneState::Disputed;

    emit_cpi!(DisputeOpened {
        escrow: escrow.key(),
        milestone: index,
        opened_by: party,
    });

    Ok(())
}
