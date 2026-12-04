//! Events are emitted with `emit_cpi!` rather than `emit!`, because RPC
//! truncates long program logs and an indexer that misses a release would
//! report the wrong balance. A CPI event lands in the transaction's inner
//! instructions, which are never truncated.

use anchor_lang::prelude::*;

#[event]
pub struct EscrowCreated {
    pub escrow: Pubkey,
    pub buyer: Pubkey,
    pub seller: Pubkey,
    pub arbiter: Pubkey,
    pub mint: Pubkey,
    pub escrow_id: u64,
    pub total: u64,
    pub milestone_count: u8,
    pub deadline: i64,
    pub review_window: i64,
}

#[event]
pub struct EscrowFunded {
    pub escrow: Pubkey,
    pub amount: u64,
}

#[event]
pub struct DeliveryMarked {
    pub escrow: Pubkey,
    pub milestone: u8,
    pub evidence_hash: [u8; 32],
    pub delivered_at: i64,
}

#[event]
pub struct MilestoneReleased {
    pub escrow: Pubkey,
    pub milestone: u8,
    pub amount: u64,
    /// True when the milestone still has a balance after this release.
    pub partial: bool,
}

#[event]
pub struct DisputeOpened {
    pub escrow: Pubkey,
    pub milestone: u8,
    pub opened_by: Pubkey,
}

#[event]
pub struct DisputeResolved {
    pub escrow: Pubkey,
    pub milestone: u8,
    pub seller_amount: u64,
    pub buyer_amount: u64,
}

#[event]
pub struct MilestoneRefunded {
    pub escrow: Pubkey,
    pub milestone: u8,
    pub amount: u64,
}

#[event]
pub struct EscrowClosed {
    pub escrow: Pubkey,
    pub released: u64,
    pub refunded: u64,
}
