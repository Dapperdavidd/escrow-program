//! The one place tokens leave the vault.
//!
//! Every payout in this program goes through [`Payout::send`], so there is a
//! single function to read when you want to know how funds can move. The
//! vault's authority is the `Escrow` PDA, which means this program signs for it
//! and nobody else can.

use anchor_lang::prelude::*;
use anchor_spl::token_interface::{
    close_account, transfer_checked, CloseAccount, Mint, TokenAccount, TokenInterface,
    TransferChecked,
};

use crate::constants::ESCROW_SEED;
use crate::error::EscrowError;
use crate::state::Escrow;

/// Holds the escrow's PDA seeds so they can be borrowed for a signed CPI.
///
/// The seeds have to outlive the call, and two of them are derived values, so
/// they live in a struct rather than in temporaries at the call site.
pub struct EscrowSigner {
    buyer: Pubkey,
    escrow_id: [u8; 8],
    bump: [u8; 1],
}

impl EscrowSigner {
    pub fn new(escrow: &Escrow) -> Self {
        Self {
            buyer: escrow.buyer,
            escrow_id: escrow.escrow_id.to_le_bytes(),
            bump: [escrow.bump],
        }
    }

    pub fn seeds(&self) -> [&[u8]; 4] {
        [
            ESCROW_SEED,
            self.buyer.as_ref(),
            self.escrow_id.as_ref(),
            self.bump.as_ref(),
        ]
    }
}

/// Everything a payout needs, gathered so the call sites stay short.
pub struct Payout<'a, 'info> {
    pub escrow: &'a Account<'info, Escrow>,
    pub vault: &'a InterfaceAccount<'info, TokenAccount>,
    pub mint: &'a InterfaceAccount<'info, Mint>,
    pub token_program: &'a Interface<'info, TokenInterface>,
}

impl<'info> Payout<'_, 'info> {
    /// Moves `amount` out of the vault to `destination`, signed by the escrow PDA.
    ///
    /// The caller is responsible for having checked that `destination` belongs
    /// to the buyer or the seller; see [`require_party_account`].
    pub fn send(
        &self,
        destination: &InterfaceAccount<'info, TokenAccount>,
        amount: u64,
    ) -> Result<()> {
        let signer = EscrowSigner::new(self.escrow);

        transfer_checked(
            CpiContext::new_with_signer(
                self.token_program.key(),
                TransferChecked {
                    from: self.vault.to_account_info(),
                    mint: self.mint.to_account_info(),
                    to: destination.to_account_info(),
                    authority: self.escrow.to_account_info(),
                },
                &[&signer.seeds()],
            ),
            amount,
            self.mint.decimals,
        )
    }
}

/// Empties the vault and hands its rent back, which is how both endings of an
/// escrow finish: `cancel_unfunded` before any money moved and `close_escrow`
/// after everything settled.
///
/// The sweep matters more than it looks. A token account can be sent tokens by
/// anyone, so a stranger could leave a single unit in the vault and the close
/// would fail forever, stranding the buyer's rent for the price of dust. So
/// rather than refusing to close a non-empty vault, this sends whatever is in
/// there to the buyer first. Any surplus is a gift from whoever sent it and is
/// deliberately not counted as `refunded`, which only tracks escrowed money.
pub struct VaultClosure<'a, 'info> {
    pub escrow: &'a Account<'info, Escrow>,
    pub vault: &'a mut InterfaceAccount<'info, TokenAccount>,
    pub mint: &'a InterfaceAccount<'info, Mint>,
    pub token_program: &'a Interface<'info, TokenInterface>,
    pub buyer_token_account: &'a InterfaceAccount<'info, TokenAccount>,
    pub rent_destination: AccountInfo<'info>,
}

impl VaultClosure<'_, '_> {
    pub fn run(self) -> Result<()> {
        require_party_account(
            self.buyer_token_account,
            &self.escrow.buyer,
            &self.escrow.mint,
        )?;

        let surplus = self.vault.amount;
        if surplus > 0 {
            Payout {
                escrow: self.escrow,
                vault: self.vault,
                mint: self.mint,
                token_program: self.token_program,
            }
            .send(self.buyer_token_account, surplus)?;
            // The CPI changed the account on chain, not the copy Anchor
            // deserialised, so the check below needs a fresh read.
            self.vault.reload()?;
        }

        // Unreachable after the sweep above, and kept as a last line of defence
        // so no future change can close a vault with money still in it.
        require!(self.vault.amount == 0, EscrowError::VaultNotEmpty);

        let signer = EscrowSigner::new(self.escrow);
        close_account(CpiContext::new_with_signer(
            self.token_program.key(),
            CloseAccount {
                account: self.vault.to_account_info(),
                destination: self.rent_destination,
                authority: self.escrow.to_account_info(),
            },
            &[&signer.seeds()],
        ))
    }
}

/// Invariant I3: tokens leaving the vault only ever land in a token account
/// held by the buyer or the seller named when the escrow was created.
///
/// Anchor's own token constraints would catch this too, but checking here lets
/// the program return `InvalidDestination`, which is the error the threat model
/// promises and the tests assert on.
pub fn require_party_account(
    account: &InterfaceAccount<TokenAccount>,
    owner: &Pubkey,
    mint: &Pubkey,
) -> Result<()> {
    require_keys_eq!(account.owner, *owner, EscrowError::InvalidDestination);
    require_keys_eq!(account.mint, *mint, EscrowError::InvalidDestination);
    Ok(())
}
