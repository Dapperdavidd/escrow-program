//! Which mints this program is willing to escrow.
//!
//! Token-2022 lets a mint authority bolt on behaviour that quietly breaks the
//! promise the vault makes. A transfer fee means less arrives than was sent, a
//! transfer hook can make a payout fail at the mint authority's whim, a
//! permanent delegate can move tokens straight out of the vault, and a pausable
//! mint can trap funds. So v1 works from an allowlist: a mint is accepted only
//! if every extension on it is one that cannot change a raw balance or stop a
//! transfer. Anything unrecognised is refused rather than assumed harmless.

use anchor_lang::prelude::*;
use anchor_spl::token_2022::spl_token_2022::extension::{
    BaseStateWithExtensions, ExtensionType, StateWithExtensions,
};
use anchor_spl::token_2022::spl_token_2022::state::Mint as MintState;
use anchor_spl::token_interface::Mint;

use crate::error::EscrowError;

/// Extensions that only affect how a balance is displayed or where metadata
/// lives. None of them can move tokens or block a `transfer_checked`.
const ALLOWED_EXTENSIONS: &[ExtensionType] = &[
    ExtensionType::Uninitialized,
    ExtensionType::MetadataPointer,
    ExtensionType::TokenMetadata,
    ExtensionType::GroupPointer,
    ExtensionType::TokenGroup,
    ExtensionType::GroupMemberPointer,
    ExtensionType::TokenGroupMember,
    ExtensionType::InterestBearingConfig,
    ExtensionType::ScaledUiAmount,
];

/// Rejects a mint this program will not escrow.
///
/// Called once, at creation, and the mint is pinned on the escrow account
/// afterwards, so no later instruction can be handed a different one.
pub fn assert_supported(mint: &InterfaceAccount<Mint>) -> Result<()> {
    let account = mint.to_account_info();

    // The original token program has no extensions, so there is nothing to
    // read and nothing to reject.
    if account.owner == &anchor_spl::token::ID {
        return Ok(());
    }

    let data = account.try_borrow_data()?;
    let parsed = StateWithExtensions::<MintState>::unpack(&data)
        .map_err(|_| error!(EscrowError::UnsupportedMint))?;

    for extension in parsed
        .get_extension_types()
        .map_err(|_| error!(EscrowError::UnsupportedMint))?
    {
        require!(
            ALLOWED_EXTENSIONS.contains(&extension),
            EscrowError::UnsupportedMint
        );
    }

    Ok(())
}
