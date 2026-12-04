use anchor_lang::prelude::*;
use anchor_spl::token_interface::{Mint, TokenAccount, TokenInterface};

use crate::constants::{ESCROW_SEED, ESCROW_VERSION, VAULT_SEED};
use crate::error::EscrowError;
use crate::events::EscrowCreated;
use crate::mint_policy;
use crate::state::{Escrow, EscrowStatus};

#[event_cpi]
#[derive(Accounts)]
#[instruction(escrow_id: u64)]
pub struct CreateEscrow<'info> {
    #[account(mut)]
    pub buyer: Signer<'info>,

    /// CHECK: Only its address is used. The buyer names the counterparty when
    /// opening the deal, the address is pinned on the escrow, and every later
    /// instruction checks against the pinned value.
    pub seller: UncheckedAccount<'info>,

    /// CHECK: Only its address is used, pinned and checked the same way as the
    /// seller.
    pub arbiter: UncheckedAccount<'info>,

    /// The one mint this deal settles in. Vetted here and pinned on the escrow,
    /// so no later instruction can be handed a different one.
    pub mint: InterfaceAccount<'info, Mint>,

    /// Boxed, here and everywhere else it appears. An `Escrow` is 717 bytes
    /// and `Account` holds its deserialised value inline, so on an instruction
    /// with several token accounts the lot stops fitting in a 4 KB BPF stack
    /// frame. Moving it to the heap costs one allocation and keeps the
    /// instructions uniform.
    #[account(
        init,
        payer = buyer,
        space = Escrow::LEN,
        seeds = [ESCROW_SEED, buyer.key().as_ref(), &escrow_id.to_le_bytes()],
        bump,
    )]
    pub escrow: Box<Account<'info, Escrow>>,

    /// Holds the locked tokens. Its authority is the escrow PDA, so only this
    /// program can move them.
    #[account(
        init,
        payer = buyer,
        seeds = [VAULT_SEED, escrow.key().as_ref()],
        bump,
        token::mint = mint,
        token::authority = escrow,
        token::token_program = token_program,
    )]
    pub vault: InterfaceAccount<'info, TokenAccount>,

    pub token_program: Interface<'info, TokenInterface>,
    pub system_program: Program<'info, System>,
}

pub fn handler(
    ctx: Context<CreateEscrow>,
    escrow_id: u64,
    total: u64,
    milestone_amounts: Vec<u64>,
    deadline: i64,
    review_window: u32,
) -> Result<()> {
    let buyer = ctx.accounts.buyer.key();
    let seller = ctx.accounts.seller.key();
    let arbiter = ctx.accounts.arbiter.key();

    // Three distinct wallets. Letting the buyer also be the arbiter would make
    // the dispute path meaningless.
    require!(
        buyer != seller && seller != arbiter && buyer != arbiter,
        EscrowError::DuplicateParty
    );

    mint_policy::assert_supported(&ctx.accounts.mint)?;

    let now = Clock::get()?.unix_timestamp;
    require!(deadline > now, EscrowError::DeadlineInPast);

    let escrow = &mut ctx.accounts.escrow;
    escrow.version = ESCROW_VERSION;
    escrow.bump = ctx.bumps.escrow;
    escrow.vault_bump = ctx.bumps.vault;
    escrow.buyer = buyer;
    escrow.seller = seller;
    escrow.arbiter = arbiter;
    escrow.mint = ctx.accounts.mint.key();
    escrow.escrow_id = escrow_id;
    escrow.released = 0;
    escrow.refunded = 0;
    escrow.deadline = deadline;
    escrow.review_window = i64::from(review_window);
    escrow.created_at = now;
    escrow.status = EscrowStatus::Created;

    // The caller states the total it means to lock and the program checks the
    // milestones add up to it, so a client that miscounts fails here rather
    // than locking the wrong amount.
    let summed = escrow.set_milestones(&milestone_amounts)?;
    require!(summed == total, EscrowError::AmountMismatch);
    escrow.total = total;

    emit_cpi!(EscrowCreated {
        escrow: escrow.key(),
        buyer,
        seller,
        arbiter,
        mint: escrow.mint,
        escrow_id,
        total,
        milestone_count: escrow.milestone_count,
        deadline,
        review_window: escrow.review_window,
    });

    Ok(())
}
