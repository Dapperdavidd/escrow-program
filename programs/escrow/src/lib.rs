//! Milestone escrow for cross-border trade.
//!
//! A buyer locks one token in a vault the program owns and releases it
//! milestone by milestone as goods arrive. If the seller never delivers the
//! buyer gets the money back after the deadline; if the buyer goes quiet the
//! seller can claim a delivered milestone once the review window closes; and if
//! the two disagree a named arbiter splits that milestone. Nobody, including
//! the arbiter, can send the funds anywhere but the buyer or the seller.
//!
//! Start with `state.rs` for the data model, then `instructions/` for the
//! rules. `vault.rs` is the only code that moves tokens out.

pub mod constants;
pub mod error;
pub mod events;
pub mod instructions;
pub mod mint_policy;
pub mod state;
pub mod vault;

use anchor_lang::prelude::*;

pub use constants::*;
pub use error::EscrowError;
pub use events::*;
pub use instructions::*;
pub use state::*;

declare_id!("HRzHDTzf8JGePsqPWykkMzRSP1W7HxC9sqQaLM8Y4Rcb");

#[program]
pub mod escrow {
    use super::*;

    /// Opens a deal and its empty vault. Signed by the buyer, who picks the
    /// `escrow_id` so they can run several deals at once.
    pub fn create_escrow(
        ctx: Context<CreateEscrow>,
        escrow_id: u64,
        total: u64,
        milestone_amounts: Vec<u64>,
        deadline: i64,
        review_window: u32,
    ) -> Result<()> {
        create_escrow::handler(
            ctx,
            escrow_id,
            total,
            milestone_amounts,
            deadline,
            review_window,
        )
    }

    /// Moves the whole total into the vault.
    pub fn fund(ctx: Context<Fund>) -> Result<()> {
        fund::handler(ctx)
    }

    /// Closes a deal that was never funded and returns the rent.
    pub fn cancel_unfunded(ctx: Context<CancelUnfunded>) -> Result<()> {
        cancel_unfunded::handler(ctx)
    }

    /// Seller records a shipment and the hash of the paperwork behind it.
    pub fn mark_delivered(
        ctx: Context<MarkDelivered>,
        index: u8,
        evidence_hash: [u8; 32],
    ) -> Result<()> {
        mark_delivered::handler(ctx, index, evidence_hash)
    }

    /// Buyer pays out all or part of a milestone.
    pub fn release(ctx: Context<Release>, index: u8, amount: u64) -> Result<()> {
        release::handler(ctx, index, amount)
    }

    /// Seller takes a delivered milestone the buyer never answered.
    pub fn claim_after_review(ctx: Context<ClaimAfterReview>, index: u8) -> Result<()> {
        claim_after_review::handler(ctx, index)
    }

    /// Buyer or seller freezes one milestone for the arbiter.
    pub fn open_dispute(ctx: Context<OpenDispute>, index: u8) -> Result<()> {
        open_dispute::handler(ctx, index)
    }

    /// Arbiter splits a disputed milestone between the two parties.
    pub fn resolve_dispute(
        ctx: Context<ResolveDispute>,
        index: u8,
        seller_amount: u64,
    ) -> Result<()> {
        resolve_dispute::handler(ctx, index, seller_amount)
    }

    /// Returns undelivered milestones to the buyer after the deadline. Anyone
    /// may call this.
    pub fn refund_expired(ctx: Context<RefundExpired>) -> Result<()> {
        refund_expired::handler(ctx)
    }

    /// Closes a settled deal and returns the rent to the buyer.
    pub fn close_escrow(ctx: Context<CloseEscrow>) -> Result<()> {
        close_escrow::handler(ctx)
    }
}
