/// Seed prefix for the `Escrow` state account.
pub const ESCROW_SEED: &[u8] = b"escrow";

/// Seed prefix for the token vault owned by the `Escrow` PDA.
pub const VAULT_SEED: &[u8] = b"vault";

/// Most milestones one deal can carry. The array is fixed so the account size
/// is known at creation and never needs a realloc.
pub const MAX_MILESTONES: usize = 8;

/// Layout version written into every new escrow. Bumping it lets a future
/// release reject accounts it does not understand instead of misreading them.
pub const ESCROW_VERSION: u8 = 1;
