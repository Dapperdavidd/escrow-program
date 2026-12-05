//! The chain the tests run on.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use anchor_lang::prelude::*;
use anchor_lang::solana_program::program_pack::Pack;
use anchor_spl::token::spl_token;
use anchor_spl::token_2022::spl_token_2022;
use litesvm::types::TransactionResult;
use litesvm::LiteSVM;
use solana_instruction::Instruction;
use solana_keypair::Keypair;
use solana_message::{Message, VersionedMessage};
use solana_signer::Signer as _;
use solana_transaction::versioned::VersionedTransaction;
use spl_token_2022::extension::{BaseStateWithExtensions, ExtensionType, StateWithExtensions};

/// Decimals on the test mint, matching USDC.
pub const DECIMALS: u8 = 6;

const ONE_SOL: u64 = 1_000_000_000;

/// Converts a whole-token amount into base units, so test numbers read like
/// prices rather than like integers.
pub fn usdc(whole: u64) -> u64 {
    whole * 10u64.pow(DECIMALS as u32)
}

/// A Token-2022 mint extension a test wants to put on its mint.
///
/// The first three are the ones the program refuses outright; the last is on
/// the allowlist and is here to prove the policy is not just "reject all of
/// Token-2022".
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MintExtension {
    TransferFee,
    TransferHook,
    PermanentDelegate,
    MetadataPointer,
}

impl MintExtension {
    fn extension_type(self) -> ExtensionType {
        match self {
            MintExtension::TransferFee => ExtensionType::TransferFeeConfig,
            MintExtension::TransferHook => ExtensionType::TransferHook,
            MintExtension::PermanentDelegate => ExtensionType::PermanentDelegate,
            MintExtension::MetadataPointer => ExtensionType::MetadataPointer,
        }
    }
}

/// A chain with the escrow program, the token programs, a mint and four funded
/// wallets on it.
///
/// Only addresses are public. The keypairs sit in `wallets`, which is how
/// [`World::send`] can sign for whoever the instructions name without every
/// test having to pass a signer list.
pub struct World {
    pub svm: LiteSVM,
    pub payer: Pubkey,
    pub buyer: Pubkey,
    pub seller: Pubkey,
    pub arbiter: Pubkey,
    /// A wallet with no role in any deal, for the negative tests.
    pub outsider: Pubkey,
    pub mint: Pubkey,
    pub token_program: Pubkey,
    wallets: HashMap<Pubkey, Arc<Keypair>>,
    /// Counter behind the keypairs in a deterministic world. `None` in a normal
    /// one, where keypairs are random. See [`World::deterministic`].
    key_counter: Option<u32>,
}

impl World {
    /// A world using the original SPL Token program, which is what a real USDC
    /// deal would use today.
    pub fn new() -> Self {
        let mut world = Self::bare(None);
        world.mint = world.create_spl_mint();
        world
    }

    /// A world whose keypairs come from a counter rather than from randomness,
    /// so every address is the same on every run.
    ///
    /// This exists for the compute-unit benchmarks. Anchor derives the escrow
    /// and vault PDAs on chain with `bump` and no explicit value, so the
    /// program loops over `create_program_address` until it finds the canonical
    /// bump, and how many times round that loop it goes depends on the buyer's
    /// public key. With random keypairs the same instruction costs up to 1,500
    /// units more or less from one run to the next, which is noise in a
    /// regression check. The tests use [`World::new`]: they assert on
    /// behaviour, not on cost, and random addresses are the better default
    /// there.
    pub fn deterministic() -> Self {
        let mut world = Self::bare(Some(0));
        world.mint = world.create_spl_mint();
        world
    }

    /// A world using Token-2022, with the given extensions on the mint.
    pub fn new_token_2022(extensions: &[MintExtension]) -> Self {
        let mut world = Self::bare(None);
        world.token_program = spl_token_2022::ID;
        world.mint = world.create_token_2022_mint(extensions);
        world
    }

    fn bare(key_counter: Option<u32>) -> Self {
        let mut svm = LiteSVM::new();
        svm.add_program(escrow::ID, &program_binary())
            .expect("the escrow program should load");

        let mut world = Self {
            svm,
            payer: Pubkey::default(),
            buyer: Pubkey::default(),
            seller: Pubkey::default(),
            arbiter: Pubkey::default(),
            outsider: Pubkey::default(),
            mint: Pubkey::default(),
            token_program: spl_token::ID,
            wallets: HashMap::new(),
            key_counter,
        };

        world.payer = world.new_wallet();
        world.buyer = world.new_wallet();
        world.seller = world.new_wallet();
        world.arbiter = world.new_wallet();
        world.outsider = world.new_wallet();

        world
    }

    /// A fresh keypair: random normally, derived from the counter in a
    /// deterministic world.
    fn new_keypair(&mut self) -> Keypair {
        match &mut self.key_counter {
            None => Keypair::new(),
            Some(counter) => {
                *counter += 1;
                let mut seed = [0u8; 32];
                seed[..4].copy_from_slice(&counter.to_le_bytes());
                Keypair::new_from_array(seed)
            }
        }
    }

    /// Adds a funded wallet the world can sign for, and returns its address.
    pub fn new_wallet(&mut self) -> Pubkey {
        let wallet = Arc::new(self.new_keypair());
        let address = wallet.pubkey();
        self.svm
            .airdrop(&address, 10 * ONE_SOL)
            .expect("airdrop should succeed");
        self.wallets.insert(address, wallet);
        address
    }

    /// Signs and sends a transaction, working out the signers from the
    /// instructions themselves.
    ///
    /// Tests never pass a signer list: they build an instruction naming whoever
    /// is meant to sign it and the harness finds the key. That is what makes
    /// the signer matrix test a one-liner per case.
    pub fn send(&mut self, instructions: &[Instruction]) -> TransactionResult {
        let payer = self.payer;
        let mut signers: Vec<Arc<Keypair>> = vec![self.wallets[&payer].clone()];

        for instruction in instructions {
            for account in &instruction.accounts {
                if account.is_signer && account.pubkey != payer {
                    let wallet = self
                        .wallets
                        .get(&account.pubkey)
                        .unwrap_or_else(|| panic!("no key for signer {}", account.pubkey));
                    if !signers.iter().any(|s| s.pubkey() == account.pubkey) {
                        signers.push(wallet.clone());
                    }
                }
            }
        }

        let message =
            Message::new_with_blockhash(instructions, Some(&payer), &self.svm.latest_blockhash());
        let signer_refs: Vec<&Keypair> = signers.iter().map(Arc::as_ref).collect();
        let transaction =
            VersionedTransaction::try_new(VersionedMessage::Legacy(message), &signer_refs)
                .expect("the transaction should sign");

        let result = self.svm.send_transaction(transaction);
        // Two identical instructions in one test would otherwise collide in the
        // transaction history, so every send gets a fresh blockhash.
        self.svm.expire_blockhash();
        result
    }

    /// Creates an empty token account for `owner` on the world's mint.
    ///
    /// Plain accounts rather than associated token accounts, because the tests
    /// need several accounts for the same owner and one owned by a stranger.
    pub fn token_account(&mut self, owner: Pubkey) -> Pubkey {
        let mint = self.mint;
        self.token_account_on(mint, owner)
    }

    /// Creates an empty token account on a mint other than the world's, for the
    /// tests that check an escrow refuses a foreign mint.
    pub fn token_account_on(&mut self, mint: Pubkey, owner: Pubkey) -> Pubkey {
        let account = self.new_keypair();
        let space = self.token_account_space(&mint);
        let rent = self.svm.minimum_balance_for_rent_exemption(space);

        let create = self.create_account_instruction(&account.pubkey(), rent, space);
        let initialize = spl_token_2022::instruction::initialize_account3(
            &self.token_program,
            &account.pubkey(),
            &mint,
            &owner,
        )
        .expect("initialize_account3 should build");

        let keypair = Arc::new(account);
        self.wallets.insert(keypair.pubkey(), keypair.clone());
        self.send(&[create, initialize])
            .expect("creating a token account should succeed");

        keypair.pubkey()
    }

    /// Mints `amount` into an existing token account, on whichever mint that
    /// account belongs to.
    pub fn mint_to(&mut self, account: Pubkey, amount: u64) {
        let mint = self.mint_of(&account);
        let instruction = spl_token_2022::instruction::mint_to(
            &self.token_program,
            &mint,
            &account,
            &self.payer,
            &[],
            amount,
        )
        .expect("mint_to should build");
        self.send(&[instruction]).expect("minting should succeed");
    }

    fn mint_of(&self, token_account: &Pubkey) -> Pubkey {
        let account = self
            .svm
            .get_account(token_account)
            .expect("the token account should exist");
        StateWithExtensions::<spl_token_2022::state::Account>::unpack(&account.data)
            .expect("the token account should parse")
            .base
            .mint
    }

    pub fn balance(&self, token_account: &Pubkey) -> u64 {
        let account = self
            .svm
            .get_account(token_account)
            .expect("the token account should exist");
        StateWithExtensions::<spl_token_2022::state::Account>::unpack(&account.data)
            .expect("the token account should parse")
            .base
            .amount
    }

    pub fn lamports(&self, address: &Pubkey) -> u64 {
        self.svm.get_balance(address).unwrap_or_default()
    }

    pub fn account_exists(&self, address: &Pubkey) -> bool {
        self.svm
            .get_account(address)
            .is_some_and(|account| !account.data.is_empty())
    }

    /// Reads and deserialises an escrow account.
    pub fn escrow(&self, address: &Pubkey) -> escrow::state::Escrow {
        let account = self
            .svm
            .get_account(address)
            .expect("the escrow account should exist");
        escrow::state::Escrow::try_deserialize(&mut account.data.as_slice())
            .expect("the escrow account should parse")
    }

    pub fn now(&self) -> i64 {
        self.svm.get_sysvar::<Clock>().unix_timestamp
    }

    /// Moves the clock forward. Several rules in the program hang off time, so
    /// every test that exercises one of them calls this.
    pub fn warp(&mut self, seconds: i64) {
        let mut clock = self.svm.get_sysvar::<Clock>();
        clock.unix_timestamp += seconds;
        self.svm.set_sysvar(&clock);
    }

    fn token_account_space(&self, mint: &Pubkey) -> usize {
        if self.token_program == spl_token::ID {
            spl_token::state::Account::LEN
        } else {
            // A Token-2022 account on a mint with extensions carries matching
            // account-side extensions, so the length has to be calculated.
            let mint = self.svm.get_account(mint).expect("mint should exist");
            let parsed = StateWithExtensions::<spl_token_2022::state::Mint>::unpack(&mint.data)
                .expect("mint should parse");
            let on_mint = parsed
                .get_extension_types()
                .expect("extension list should read");
            let required = ExtensionType::get_required_init_account_extensions(&on_mint);
            ExtensionType::try_calculate_account_len::<spl_token_2022::state::Account>(&required)
                .expect("account length should calculate")
        }
    }

    /// A second mint, so a test can try to settle one escrow with another
    /// deal's token.
    pub fn new_mint(&mut self) -> Pubkey {
        if self.token_program == spl_token::ID {
            self.create_spl_mint()
        } else {
            self.create_token_2022_mint(&[])
        }
    }

    fn create_spl_mint(&mut self) -> Pubkey {
        let mint = self.new_keypair();
        let space = spl_token::state::Mint::LEN;
        let rent = self.svm.minimum_balance_for_rent_exemption(space);

        let create = self.create_account_instruction(&mint.pubkey(), rent, space);
        let initialize = spl_token::instruction::initialize_mint2(
            &spl_token::ID,
            &mint.pubkey(),
            &self.payer,
            None,
            DECIMALS,
        )
        .expect("initialize_mint2 should build");

        let keypair = Arc::new(mint);
        self.wallets.insert(keypair.pubkey(), keypair.clone());
        self.send(&[create, initialize])
            .expect("creating the mint should succeed");

        keypair.pubkey()
    }

    fn create_token_2022_mint(&mut self, extensions: &[MintExtension]) -> Pubkey {
        let mint = self.new_keypair();
        let address = mint.pubkey();
        let authority = self.payer;

        let types: Vec<ExtensionType> = extensions
            .iter()
            .map(|extension| extension.extension_type())
            .collect();
        let space = ExtensionType::try_calculate_account_len::<spl_token_2022::state::Mint>(&types)
            .expect("mint length should calculate");
        let rent = self.svm.minimum_balance_for_rent_exemption(space);

        // Extensions have to be initialised before the mint itself.
        let mut instructions = vec![self.create_account_instruction(&address, rent, space)];
        for extension in extensions {
            instructions.push(initialize_extension(*extension, &address, &authority));
        }
        instructions.push(
            spl_token_2022::instruction::initialize_mint2(
                &spl_token_2022::ID,
                &address,
                &authority,
                None,
                DECIMALS,
            )
            .expect("initialize_mint2 should build"),
        );

        let keypair = Arc::new(mint);
        self.wallets.insert(address, keypair);
        self.send(&instructions)
            .expect("creating the Token-2022 mint should succeed");

        address
    }

    /// Creates a rent-exempt account owned by whichever token program this
    /// world is using.
    fn create_account_instruction(
        &self,
        address: &Pubkey,
        lamports: u64,
        space: usize,
    ) -> Instruction {
        solana_system_interface::instruction::create_account(
            &self.payer,
            address,
            lamports,
            space as u64,
            &self.token_program,
        )
    }
}

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}

fn initialize_extension(
    extension: MintExtension,
    mint: &Pubkey,
    authority: &Pubkey,
) -> Instruction {
    match extension {
        MintExtension::TransferFee => {
            spl_token_2022::extension::transfer_fee::instruction::initialize_transfer_fee_config(
                &spl_token_2022::ID,
                mint,
                Some(authority),
                Some(authority),
                100,
                1_000_000,
            )
            .expect("transfer fee config should build")
        }
        MintExtension::TransferHook => {
            spl_token_2022::extension::transfer_hook::instruction::initialize(
                &spl_token_2022::ID,
                mint,
                Some(*authority),
                Some(*authority),
            )
            .expect("transfer hook should build")
        }
        MintExtension::PermanentDelegate => {
            spl_token_2022::instruction::initialize_permanent_delegate(
                &spl_token_2022::ID,
                mint,
                authority,
            )
            .expect("permanent delegate should build")
        }
        MintExtension::MetadataPointer => {
            spl_token_2022::extension::metadata_pointer::instruction::initialize(
                &spl_token_2022::ID,
                mint,
                Some(*authority),
                Some(*mint),
            )
            .expect("metadata pointer should build")
        }
    }
}

/// Reads the compiled program off disk.
fn program_binary() -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("target/deploy/escrow.so");
    std::fs::read(&path).unwrap_or_else(|_| {
        panic!(
            "{} is missing. Run `anchor build --arch v0` before the tests.",
            path.display()
        )
    })
}
