//! One escrow inside a [`World`], plus the instruction builders for it.
//!
//! Each instruction has two entry points: a `*_ix` builder that spells out
//! every account so a test can substitute one, and a short method that fills in
//! the obvious accounts and sends the transaction. Happy-path tests use the
//! short form; negative tests use the builder.

use anchor_lang::prelude::*;
use anchor_lang::{InstructionData, ToAccountMetas};
use escrow::constants::{ESCROW_SEED, VAULT_SEED};
use litesvm::types::TransactionResult;
use solana_instruction::Instruction;

use crate::world::{usdc, World};

const DAY: i64 = 24 * 60 * 60;

/// Defaults that most tests are happy with: three milestones, a deadline a
/// month out and a week-long review window.
pub struct DealBuilder {
    escrow_id: u64,
    amounts: Vec<u64>,
    seconds_to_deadline: i64,
    review_window: u32,
    /// Overrides the total the program is told to expect, for the one test that
    /// checks the milestones have to add up.
    stated_total: Option<u64>,
    /// Overrides, so a test can hand `create_escrow` a party or a mint it
    /// should refuse.
    seller: Option<Pubkey>,
    arbiter: Option<Pubkey>,
    mint: Option<Pubkey>,
}

impl Default for DealBuilder {
    fn default() -> Self {
        Self {
            escrow_id: 1,
            amounts: vec![usdc(10_000), usdc(8_000), usdc(7_000)],
            seconds_to_deadline: 30 * DAY,
            review_window: 7 * DAY as u32,
            stated_total: None,
            seller: None,
            arbiter: None,
            mint: None,
        }
    }
}

impl DealBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn escrow_id(mut self, id: u64) -> Self {
        self.escrow_id = id;
        self
    }

    pub fn milestones(mut self, amounts: &[u64]) -> Self {
        self.amounts = amounts.to_vec();
        self
    }

    pub fn review_window(mut self, seconds: u32) -> Self {
        self.review_window = seconds;
        self
    }

    pub fn deadline_in(mut self, seconds: i64) -> Self {
        self.seconds_to_deadline = seconds;
        self
    }

    pub fn stated_total(mut self, total: u64) -> Self {
        self.stated_total = Some(total);
        self
    }

    pub fn seller(mut self, seller: Pubkey) -> Self {
        self.seller = Some(seller);
        self
    }

    pub fn arbiter(mut self, arbiter: Pubkey) -> Self {
        self.arbiter = Some(arbiter);
        self
    }

    pub fn mint(mut self, mint: Pubkey) -> Self {
        self.mint = Some(mint);
        self
    }

    /// Builds the `create_escrow` instruction without sending it, so a test can
    /// assert on how it fails.
    pub fn create_ix(&self, world: &World) -> Instruction {
        let buyer = world.buyer;
        let escrow = escrow_address(&buyer, self.escrow_id);
        let total = self
            .stated_total
            .unwrap_or_else(|| self.amounts.iter().sum());

        Instruction {
            program_id: escrow::ID,
            accounts: escrow::accounts::CreateEscrow {
                buyer,
                seller: self.seller.unwrap_or(world.seller),
                arbiter: self.arbiter.unwrap_or(world.arbiter),
                mint: self.mint.unwrap_or(world.mint),
                escrow,
                vault: vault_address(&escrow),
                token_program: world.token_program,
                system_program: anchor_lang::system_program::ID,
                event_authority: event_authority(),
                program: escrow::ID,
            }
            .to_account_metas(None),
            data: escrow::instruction::CreateEscrow {
                escrow_id: self.escrow_id,
                total,
                milestone_amounts: self.amounts.clone(),
                deadline: world.now() + self.seconds_to_deadline,
                review_window: self.review_window,
            }
            .data(),
        }
    }

    /// Creates the escrow and the buyer's and seller's token accounts, and
    /// gives the buyer enough to fund the deal.
    pub fn create(self, world: &mut World) -> Deal {
        let instruction = self.create_ix(world);
        world
            .send(&[instruction])
            .expect("create_escrow should succeed");

        let buyer = world.buyer;
        let escrow = escrow_address(&buyer, self.escrow_id);
        let total: u64 = self.amounts.iter().sum();

        let buyer_token = world.token_account(buyer);
        let seller = world.seller;
        let seller_token = world.token_account(seller);
        world.mint_to(buyer_token, total);

        Deal {
            escrow,
            vault: vault_address(&escrow),
            escrow_id: self.escrow_id,
            amounts: self.amounts,
            total,
            review_window: self.review_window as i64,
            seconds_to_deadline: self.seconds_to_deadline,
            buyer_token,
            seller_token,
        }
    }

    /// The usual starting point: a created and funded escrow.
    pub fn funded(self, world: &mut World) -> Deal {
        let deal = self.create(world);
        deal.fund(world).expect("fund should succeed");
        deal
    }
}

pub struct Deal {
    pub escrow: Pubkey,
    pub vault: Pubkey,
    pub escrow_id: u64,
    pub amounts: Vec<u64>,
    pub total: u64,
    pub review_window: i64,
    pub seconds_to_deadline: i64,
    pub buyer_token: Pubkey,
    pub seller_token: Pubkey,
}

impl Deal {
    pub fn milestone_count(&self) -> u8 {
        self.amounts.len() as u8
    }

    // ---- fund ----------------------------------------------------------

    pub fn fund_ix(&self, world: &World, buyer: &Pubkey, buyer_token: &Pubkey) -> Instruction {
        Instruction {
            program_id: escrow::ID,
            accounts: escrow::accounts::Fund {
                buyer: *buyer,
                escrow: self.escrow,
                vault: self.vault,
                buyer_token_account: *buyer_token,
                mint: world.mint,
                token_program: world.token_program,
                event_authority: event_authority(),
                program: escrow::ID,
            }
            .to_account_metas(None),
            data: escrow::instruction::Fund {}.data(),
        }
    }

    pub fn fund(&self, world: &mut World) -> TransactionResult {
        let instruction = self.fund_ix(world, &world.buyer, &self.buyer_token);
        world.send(&[instruction])
    }

    // ---- cancel_unfunded ------------------------------------------------

    pub fn cancel_ix(&self, world: &World, buyer: &Pubkey) -> Instruction {
        Instruction {
            program_id: escrow::ID,
            accounts: escrow::accounts::CancelUnfunded {
                buyer: *buyer,
                escrow: self.escrow,
                vault: self.vault,
                buyer_token_account: self.buyer_token,
                mint: world.mint,
                token_program: world.token_program,
                event_authority: event_authority(),
                program: escrow::ID,
            }
            .to_account_metas(None),
            data: escrow::instruction::CancelUnfunded {}.data(),
        }
    }

    pub fn cancel(&self, world: &mut World) -> TransactionResult {
        let instruction = self.cancel_ix(world, &world.buyer);
        world.send(&[instruction])
    }

    // ---- mark_delivered -------------------------------------------------

    pub fn mark_delivered_ix(
        &self,
        seller: &Pubkey,
        index: u8,
        evidence_hash: [u8; 32],
    ) -> Instruction {
        Instruction {
            program_id: escrow::ID,
            accounts: escrow::accounts::MarkDelivered {
                seller: *seller,
                escrow: self.escrow,
                event_authority: event_authority(),
                program: escrow::ID,
            }
            .to_account_metas(None),
            data: escrow::instruction::MarkDelivered {
                index,
                evidence_hash,
            }
            .data(),
        }
    }

    pub fn mark_delivered(&self, world: &mut World, index: u8) -> TransactionResult {
        let instruction = self.mark_delivered_ix(&world.seller, index, evidence_hash(index));
        world.send(&[instruction])
    }

    // ---- release --------------------------------------------------------

    pub fn release_ix(
        &self,
        world: &World,
        buyer: &Pubkey,
        destination: &Pubkey,
        index: u8,
        amount: u64,
    ) -> Instruction {
        Instruction {
            program_id: escrow::ID,
            accounts: escrow::accounts::Release {
                buyer: *buyer,
                escrow: self.escrow,
                vault: self.vault,
                seller: world.seller,
                seller_token_account: *destination,
                mint: world.mint,
                token_program: world.token_program,
                event_authority: event_authority(),
                program: escrow::ID,
            }
            .to_account_metas(None),
            data: escrow::instruction::Release { index, amount }.data(),
        }
    }

    pub fn release(&self, world: &mut World, index: u8, amount: u64) -> TransactionResult {
        let instruction = self.release_ix(world, &world.buyer, &self.seller_token, index, amount);
        world.send(&[instruction])
    }

    // ---- claim_after_review ---------------------------------------------

    pub fn claim_ix(
        &self,
        world: &World,
        seller: &Pubkey,
        destination: &Pubkey,
        index: u8,
    ) -> Instruction {
        Instruction {
            program_id: escrow::ID,
            accounts: escrow::accounts::ClaimAfterReview {
                seller: *seller,
                escrow: self.escrow,
                vault: self.vault,
                seller_token_account: *destination,
                mint: world.mint,
                token_program: world.token_program,
                event_authority: event_authority(),
                program: escrow::ID,
            }
            .to_account_metas(None),
            data: escrow::instruction::ClaimAfterReview { index }.data(),
        }
    }

    pub fn claim(&self, world: &mut World, index: u8) -> TransactionResult {
        let instruction = self.claim_ix(world, &world.seller, &self.seller_token, index);
        world.send(&[instruction])
    }

    // ---- open_dispute ---------------------------------------------------

    pub fn open_dispute_ix(&self, party: &Pubkey, index: u8) -> Instruction {
        Instruction {
            program_id: escrow::ID,
            accounts: escrow::accounts::OpenDispute {
                party: *party,
                escrow: self.escrow,
                event_authority: event_authority(),
                program: escrow::ID,
            }
            .to_account_metas(None),
            data: escrow::instruction::OpenDispute { index }.data(),
        }
    }

    pub fn open_dispute(&self, world: &mut World, index: u8) -> TransactionResult {
        let instruction = self.open_dispute_ix(&world.buyer, index);
        world.send(&[instruction])
    }

    // ---- resolve_dispute ------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    pub fn resolve_ix(
        &self,
        world: &World,
        arbiter: &Pubkey,
        buyer_destination: &Pubkey,
        seller_destination: &Pubkey,
        index: u8,
        seller_amount: u64,
    ) -> Instruction {
        Instruction {
            program_id: escrow::ID,
            accounts: escrow::accounts::ResolveDispute {
                arbiter: *arbiter,
                escrow: self.escrow,
                vault: self.vault,
                buyer: world.buyer,
                seller: world.seller,
                buyer_token_account: *buyer_destination,
                seller_token_account: *seller_destination,
                mint: world.mint,
                token_program: world.token_program,
                event_authority: event_authority(),
                program: escrow::ID,
            }
            .to_account_metas(None),
            data: escrow::instruction::ResolveDispute {
                index,
                seller_amount,
            }
            .data(),
        }
    }

    pub fn resolve(&self, world: &mut World, index: u8, seller_amount: u64) -> TransactionResult {
        let instruction = self.resolve_ix(
            world,
            &world.arbiter,
            &self.buyer_token,
            &self.seller_token,
            index,
            seller_amount,
        );
        world.send(&[instruction])
    }

    // ---- refund_expired -------------------------------------------------

    pub fn refund_ix(&self, world: &World, destination: &Pubkey) -> Instruction {
        Instruction {
            program_id: escrow::ID,
            accounts: escrow::accounts::RefundExpired {
                escrow: self.escrow,
                vault: self.vault,
                buyer: world.buyer,
                buyer_token_account: *destination,
                mint: world.mint,
                token_program: world.token_program,
                event_authority: event_authority(),
                program: escrow::ID,
            }
            .to_account_metas(None),
            data: escrow::instruction::RefundExpired {}.data(),
        }
    }

    pub fn refund(&self, world: &mut World) -> TransactionResult {
        let instruction = self.refund_ix(world, &self.buyer_token);
        world.send(&[instruction])
    }

    // ---- close_escrow ---------------------------------------------------

    pub fn close_ix(&self, world: &World, buyer: &Pubkey) -> Instruction {
        Instruction {
            program_id: escrow::ID,
            accounts: escrow::accounts::CloseEscrow {
                buyer: *buyer,
                escrow: self.escrow,
                vault: self.vault,
                buyer_token_account: self.buyer_token,
                mint: world.mint,
                token_program: world.token_program,
                event_authority: event_authority(),
                program: escrow::ID,
            }
            .to_account_metas(None),
            data: escrow::instruction::CloseEscrow {}.data(),
        }
    }

    pub fn close(&self, world: &mut World) -> TransactionResult {
        let instruction = self.close_ix(world, &world.buyer);
        world.send(&[instruction])
    }

    // ---- reading state --------------------------------------------------

    pub fn state(&self, world: &World) -> escrow::state::Escrow {
        world.escrow(&self.escrow)
    }

    pub fn milestone(&self, world: &World, index: u8) -> escrow::state::Milestone {
        self.state(world).milestones[index as usize]
    }

    /// Moves the clock past the deadline.
    pub fn warp_past_deadline(&self, world: &mut World) {
        world.warp(self.seconds_to_deadline + 1);
    }

    /// Moves the clock past the review window.
    pub fn warp_past_review(&self, world: &mut World) {
        world.warp(self.review_window + 1);
    }
}

pub fn escrow_address(buyer: &Pubkey, escrow_id: u64) -> Pubkey {
    Pubkey::find_program_address(
        &[ESCROW_SEED, buyer.as_ref(), &escrow_id.to_le_bytes()],
        &escrow::ID,
    )
    .0
}

pub fn vault_address(escrow: &Pubkey) -> Pubkey {
    Pubkey::find_program_address(&[VAULT_SEED, escrow.as_ref()], &escrow::ID).0
}

/// The PDA `emit_cpi!` signs its self-call with. Anchor exposes it as a
/// constant on the program crate, so there is nothing to re-derive here.
pub fn event_authority() -> Pubkey {
    escrow::EVENT_AUTHORITY_AND_BUMP.0
}

/// A recognisable stand-in for the hash of a bill of lading.
pub fn evidence_hash(index: u8) -> [u8; 32] {
    let mut hash = [0u8; 32];
    hash[0] = index + 1;
    hash
}
