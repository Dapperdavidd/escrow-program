use anchor_lang::prelude::*;

use crate::constants::MAX_MILESTONES;
use crate::error::EscrowError;

/// Where the deal as a whole stands.
#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum EscrowStatus {
    /// Accounts exist, no tokens in the vault yet.
    Created,
    /// The vault holds the total and milestones can move.
    Funded,
    /// Every milestone reached a terminal state.
    Completed,
}

/// Where one milestone stands.
///
/// `Pending -> Delivered -> Released` is the normal path. `Disputed -> Resolved`
/// is the arbiter's path, and `Refunded` is the way out after the deadline.
#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum MilestoneState {
    Pending,
    Delivered,
    Released,
    Disputed,
    Resolved,
    Refunded,
}

impl MilestoneState {
    /// A terminal milestone never changes state again, which is invariant I4.
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            MilestoneState::Released | MilestoneState::Resolved | MilestoneState::Refunded
        )
    }
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, Debug)]
pub struct Milestone {
    /// What the buyer committed to this milestone.
    pub amount: u64,
    /// Paid to the seller so far, possibly over several partial releases.
    pub released: u64,
    /// Returned to the buyer so far.
    pub refunded: u64,
    pub state: MilestoneState,
    /// Hash of the seller's delivery evidence, zero until delivery is marked.
    pub evidence_hash: [u8; 32],
    /// When delivery was marked, which starts the buyer's review window.
    pub delivered_at: i64,
}

impl Milestone {
    pub const LEN: usize = 8  // amount
        + 8                   // released
        + 8                   // refunded
        + 1                   // state
        + 32                  // evidence_hash
        + 8; // delivered_at

    fn empty() -> Self {
        Self {
            amount: 0,
            released: 0,
            refunded: 0,
            state: MilestoneState::Pending,
            evidence_hash: [0u8; 32],
            delivered_at: 0,
        }
    }

    pub fn new(amount: u64) -> Self {
        Self {
            amount,
            ..Self::empty()
        }
    }

    /// What is still sitting in the vault for this milestone.
    ///
    /// `released + refunded <= amount` is invariant I2, so this cannot
    /// underflow unless that invariant is already broken.
    pub fn remaining(&self) -> Result<u64> {
        self.amount
            .checked_sub(self.released)
            .and_then(|left| left.checked_sub(self.refunded))
            .ok_or(error!(EscrowError::MathOverflow))
    }

    pub fn is_terminal(&self) -> bool {
        self.state.is_terminal()
    }

    /// Records a payment to the seller and closes the milestone if nothing is
    /// left. Returns true when the release settled the milestone in full.
    pub fn credit_seller(&mut self, amount: u64) -> Result<bool> {
        self.released = self
            .released
            .checked_add(amount)
            .ok_or(error!(EscrowError::MathOverflow))?;

        let settled = self.remaining()? == 0;
        if settled {
            self.state = MilestoneState::Released;
        }
        Ok(settled)
    }

    /// Records a refund to the buyer.
    pub fn credit_buyer(&mut self, amount: u64) -> Result<()> {
        self.refunded = self
            .refunded
            .checked_add(amount)
            .ok_or(error!(EscrowError::MathOverflow))?;
        // The caller sets the terminal state, because a refund can come from
        // either `refund_expired` or an arbiter's split.
        Ok(())
    }
}

#[account]
pub struct Escrow {
    pub version: u8,
    pub bump: u8,
    pub vault_bump: u8,
    /// Locks the funds and releases them. Also the rent payer.
    pub buyer: Pubkey,
    /// Gets paid.
    pub seller: Pubkey,
    /// Splits a disputed milestone. Can do nothing else.
    pub arbiter: Pubkey,
    /// The one mint this escrow deals in.
    pub mint: Pubkey,
    /// Chosen by the buyer, so one buyer can run many deals at once.
    pub escrow_id: u64,
    pub total: u64,
    pub released: u64,
    pub refunded: u64,
    /// Unix seconds after which undelivered milestones can be refunded.
    pub deadline: i64,
    /// Seconds the buyer has to react to a delivery before the seller may claim.
    pub review_window: i64,
    pub created_at: i64,
    pub status: EscrowStatus,
    pub milestone_count: u8,
    /// Fixed-length so the account size is known up front. Only the first
    /// `milestone_count` entries are part of the deal.
    pub milestones: [Milestone; MAX_MILESTONES],
}

impl Escrow {
    pub const LEN: usize = 8  // Anchor discriminator
        + 1 + 1 + 1           // version, bump, vault_bump
        + 32 * 4              // buyer, seller, arbiter, mint
        + 8                   // escrow_id
        + 8 * 3               // total, released, refunded
        + 8 * 3               // deadline, review_window, created_at
        + 1                   // status
        + 1                   // milestone_count
        + Milestone::LEN * MAX_MILESTONES;

    /// The milestones that belong to this deal, without the unused tail.
    pub fn live_milestones(&self) -> &[Milestone] {
        &self.milestones[..self.milestone_count as usize]
    }

    /// A bounds-checked read of one milestone. Milestones are small and
    /// `Copy`, so handing back a copy keeps the borrow checker out of the way
    /// while a payout CPI holds a shared borrow of the escrow.
    pub fn milestone(&self, index: u8) -> Result<Milestone> {
        require!(
            index < self.milestone_count,
            EscrowError::InvalidMilestoneIndex
        );
        Ok(self.milestones[index as usize])
    }

    pub fn milestone_mut(&mut self, index: u8) -> Result<&mut Milestone> {
        require!(
            index < self.milestone_count,
            EscrowError::InvalidMilestoneIndex
        );
        Ok(&mut self.milestones[index as usize])
    }

    pub fn require_status(&self, expected: EscrowStatus) -> Result<()> {
        require!(self.status == expected, EscrowError::InvalidStatus);
        Ok(())
    }

    /// Fills the milestone array from the amounts the buyer passed in and
    /// returns their total.
    pub fn set_milestones(&mut self, amounts: &[u64]) -> Result<u64> {
        require!(
            !amounts.is_empty() && amounts.len() <= MAX_MILESTONES,
            EscrowError::InvalidMilestoneCount
        );

        let mut total: u64 = 0;
        self.milestones = [Milestone::empty(); MAX_MILESTONES];
        for (slot, &amount) in self.milestones.iter_mut().zip(amounts) {
            require!(amount > 0, EscrowError::ZeroAmount);
            *slot = Milestone::new(amount);
            total = total
                .checked_add(amount)
                .ok_or(error!(EscrowError::MathOverflow))?;
        }

        self.milestone_count = amounts.len() as u8;
        Ok(total)
    }

    /// Books a payment out of the vault against the escrow totals.
    pub fn record_release(&mut self, amount: u64) -> Result<()> {
        self.released = self
            .released
            .checked_add(amount)
            .ok_or(error!(EscrowError::MathOverflow))?;
        Ok(())
    }

    /// Books a refund out of the vault against the escrow totals.
    pub fn record_refund(&mut self, amount: u64) -> Result<()> {
        self.refunded = self
            .refunded
            .checked_add(amount)
            .ok_or(error!(EscrowError::MathOverflow))?;
        Ok(())
    }

    /// Marks the deal complete once no milestone can move again. This is the
    /// "only if" half of invariant I5; the "if" half is that nothing else ever
    /// writes `Completed`.
    pub fn settle_if_finished(&mut self) {
        if self.live_milestones().iter().all(Milestone::is_terminal) {
            self.status = EscrowStatus::Completed;
        }
    }
}
