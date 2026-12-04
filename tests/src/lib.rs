//! Test harness for the escrow program.
//!
//! Everything here runs the real compiled program inside LiteSVM, so the tests
//! exercise the same bytecode that gets deployed. Two pieces matter:
//!
//! - [`World`] is the chain: a VM with the program and the token programs
//!   loaded, a mint, four funded wallets, and a clock the tests can move.
//! - [`Deal`] is one escrow in that world, with a builder for setting it up and
//!   a method per instruction.
//!
//! The split is deliberate. Happy-path tests read as plain sentences through
//! `Deal`'s methods, while negative tests reach for the `*_ix` builders to pass
//! the wrong signer or a substituted account.

pub mod deal;
pub mod invariants;
pub mod world;

pub use deal::{Deal, DealBuilder};
pub use invariants::{assert_invariants, Invariants};
pub use world::{usdc, MintExtension, World, DECIMALS};

use anchor_lang::prelude::*;
use escrow::error::EscrowError;
use litesvm::types::TransactionResult;
use solana_instruction::{error::InstructionError, Instruction};
use solana_transaction_error::TransactionError;

/// Swaps one account in a built instruction for another.
///
/// This is how the substitution tests work: build the instruction the honest
/// way, then point one account somewhere it should not be allowed to point.
/// Matching on the address rather than the position means the tests do not
/// break every time an account is added to a struct.
#[track_caller]
pub fn substitute(instruction: &mut Instruction, original: &Pubkey, replacement: Pubkey) {
    let account = instruction
        .accounts
        .iter_mut()
        .find(|account| account.pubkey == *original)
        .unwrap_or_else(|| panic!("{original} is not in this instruction"));
    account.pubkey = replacement;
}

/// Asserts a transaction failed with a particular program error.
///
/// Anchor shifts its custom error codes by 6000, so the raw code on chain is
/// the enum discriminant plus that offset.
#[track_caller]
pub fn assert_error(result: TransactionResult, expected: EscrowError) {
    let expected_code = expected as u32 + anchor_lang::error::ERROR_CODE_OFFSET;

    match result {
        Ok(_) => panic!("expected {expected:?} but the transaction succeeded"),
        Err(failure) => match failure.err {
            TransactionError::InstructionError(_, InstructionError::Custom(code))
                if code == expected_code => {}
            other => panic!(
                "expected {expected:?} (code {expected_code}) but got {other:?}\nlogs:\n{}",
                failure.meta.logs.join("\n")
            ),
        },
    }
}

/// Asserts a transaction failed with one of Anchor's own constraint errors,
/// such as a `has_one` mismatch or a missing signature.
#[track_caller]
pub fn assert_anchor_error(result: TransactionResult, expected: ErrorCode) {
    let expected_code = expected as u32;

    match result {
        Ok(_) => panic!("expected {expected:?} but the transaction succeeded"),
        Err(failure) => match failure.err {
            TransactionError::InstructionError(_, InstructionError::Custom(code))
                if code == expected_code => {}
            other => panic!(
                "expected {expected:?} (code {expected_code}) but got {other:?}\nlogs:\n{}",
                failure.meta.logs.join("\n")
            ),
        },
    }
}

/// Asserts a transaction failed, without caring how.
///
/// Used by the signer matrix, where a wrong signer can be rejected either by
/// the runtime (no signature) or by Anchor (wrong address), and either is a
/// pass.
#[track_caller]
pub fn assert_failed(result: TransactionResult) {
    if result.is_ok() {
        panic!("expected the transaction to fail but it succeeded");
    }
}
