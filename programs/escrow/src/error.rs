use anchor_lang::prelude::*;

#[error_code]
pub enum EscrowError {
    #[msg("An escrow needs between 1 and 8 milestones")]
    InvalidMilestoneCount,
    #[msg("Milestone amounts must be greater than zero")]
    ZeroAmount,
    #[msg("Milestone amounts do not add up to the escrow total")]
    AmountMismatch,
    #[msg("The deadline is in the past")]
    DeadlineInPast,
    #[msg("Buyer, seller and arbiter must be three different wallets")]
    DuplicateParty,
    #[msg("This mint carries an extension the program will not escrow")]
    UnsupportedMint,
    #[msg("The escrow is not in the right status for this instruction")]
    InvalidStatus,
    #[msg("The milestone is not in the right state for this instruction")]
    InvalidMilestoneState,
    #[msg("No milestone sits at that index")]
    InvalidMilestoneIndex,
    #[msg("Amount is larger than what is left on the milestone")]
    AmountExceedsRemaining,
    #[msg("The buyer's review window has not closed yet")]
    ReviewWindowOpen,
    #[msg("The deadline has not been reached")]
    DeadlineNotReached,
    #[msg("The deadline has passed")]
    DeadlinePassed,
    #[msg("The milestone is already disputed")]
    AlreadyDisputed,
    #[msg("Funds may only be sent to the buyer or the seller named at creation")]
    InvalidDestination,
    #[msg("The vault still holds tokens")]
    VaultNotEmpty,
    #[msg("Arithmetic overflow")]
    MathOverflow,
    #[msg("The signer does not hold a role that may do this")]
    Unauthorized,
}
