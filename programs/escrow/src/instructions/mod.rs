// Anchor's `#[program]` macro reaches the client-side account modules that
// `#[derive(Accounts)]` generates through these re-exports, so each instruction
// module is re-exported whole rather than item by item. Every one of them also
// defines a `handler`, which is the only name that collides; handlers are
// always called through their module path, as in `release::handler(..)`, so the
// ambiguity never reaches a call site.
#![allow(ambiguous_glob_reexports)]

pub mod cancel_unfunded;
pub mod claim_after_review;
pub mod close_escrow;
pub mod create_escrow;
pub mod fund;
pub mod mark_delivered;
pub mod open_dispute;
pub mod refund_expired;
pub mod release;
pub mod resolve_dispute;

pub use cancel_unfunded::*;
pub use claim_after_review::*;
pub use close_escrow::*;
pub use create_escrow::*;
pub use fund::*;
pub use mark_delivered::*;
pub use open_dispute::*;
pub use refund_expired::*;
pub use release::*;
pub use resolve_dispute::*;
