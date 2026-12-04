//! Every instruction called by every role that should not be able to call it.
//!
//! This is the test that catches a missing signer check. It is table driven on
//! purpose: adding an instruction means adding one row, and forgetting to add
//! the row is the kind of omission a reviewer spots immediately.
//!
//! `refund_expired` is absent because it has no authority account at all. That
//! is deliberate, and `refund_expired::anyone_can_trigger_it` is the test that
//! pins it down.

use anchor_lang::prelude::Pubkey;
use escrow_tests::{assert_failed, usdc, Deal, DealBuilder, World};
use solana_instruction::Instruction;

/// Who is allowed to sign an instruction.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Role {
    Buyer,
    Seller,
    Arbiter,
    BuyerOrSeller,
}

impl Role {
    fn allows(self, actor: Actor) -> bool {
        match self {
            Role::Buyer => actor == Actor::Buyer,
            Role::Seller => actor == Actor::Seller,
            Role::Arbiter => actor == Actor::Arbiter,
            Role::BuyerOrSeller => matches!(actor, Actor::Buyer | Actor::Seller),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Actor {
    Buyer,
    Seller,
    Arbiter,
    Outsider,
}

const ACTORS: [Actor; 4] = [Actor::Buyer, Actor::Seller, Actor::Arbiter, Actor::Outsider];

fn address(world: &World, actor: Actor) -> Pubkey {
    match actor {
        Actor::Buyer => world.buyer,
        Actor::Seller => world.seller,
        Actor::Arbiter => world.arbiter,
        Actor::Outsider => world.outsider,
    }
}

/// One row of the matrix: an instruction, who may sign it, and how to build it
/// for an arbitrary signer.
struct Case {
    name: &'static str,
    role: Role,
    build: fn(&World, &Deal, Pubkey) -> Instruction,
}

const CASES: &[Case] = &[
    Case {
        name: "fund",
        role: Role::Buyer,
        build: |world, deal, actor| deal.fund_ix(world, &actor, &deal.buyer_token),
    },
    Case {
        name: "cancel_unfunded",
        role: Role::Buyer,
        build: |world, deal, actor| deal.cancel_ix(world, &actor),
    },
    Case {
        name: "mark_delivered",
        role: Role::Seller,
        build: |_, deal, actor| deal.mark_delivered_ix(&actor, 0, [1u8; 32]),
    },
    Case {
        name: "release",
        role: Role::Buyer,
        build: |world, deal, actor| deal.release_ix(world, &actor, &deal.seller_token, 0, usdc(1)),
    },
    Case {
        name: "claim_after_review",
        role: Role::Seller,
        build: |world, deal, actor| deal.claim_ix(world, &actor, &deal.seller_token, 0),
    },
    Case {
        name: "open_dispute",
        role: Role::BuyerOrSeller,
        build: |_, deal, actor| deal.open_dispute_ix(&actor, 0),
    },
    Case {
        name: "resolve_dispute",
        role: Role::Arbiter,
        build: |world, deal, actor| {
            deal.resolve_ix(
                world,
                &actor,
                &deal.buyer_token,
                &deal.seller_token,
                0,
                usdc(1),
            )
        },
    },
    Case {
        name: "close_escrow",
        role: Role::Buyer,
        build: |world, deal, actor| deal.close_ix(world, &actor),
    },
];

#[test]
fn no_instruction_accepts_a_signer_outside_its_role() {
    for case in CASES {
        for actor in ACTORS {
            if case.role.allows(actor) {
                continue;
            }

            // A fresh world per case, so a rejection cannot be an accident of
            // state left over from an earlier attempt.
            let mut world = World::new();
            let deal = DealBuilder::new().funded(&mut world);
            let signer = address(&world, actor);
            let instruction = (case.build)(&world, &deal, signer);

            let result = world.send(&[instruction]);
            assert!(
                result.is_err(),
                "{} accepted {actor:?}, which is not {:?}",
                case.name,
                case.role
            );
        }
    }
}

#[test]
fn no_instruction_runs_without_its_signature() {
    for case in CASES {
        let mut world = World::new();
        let deal = DealBuilder::new().funded(&mut world);

        // Build the instruction for the right signer, then clear the signer
        // flag. The runtime should refuse it before the program is even
        // reached.
        let rightful = match case.role {
            Role::Buyer | Role::BuyerOrSeller => world.buyer,
            Role::Seller => world.seller,
            Role::Arbiter => world.arbiter,
        };
        let mut instruction = (case.build)(&world, &deal, rightful);
        for account in instruction.accounts.iter_mut() {
            if account.pubkey == rightful {
                account.is_signer = false;
            }
        }

        assert_failed(world.send(&[instruction]));
    }
}
