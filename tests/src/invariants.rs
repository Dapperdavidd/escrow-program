//! The five properties that must hold after every instruction.
//!
//! These are written once, here, and checked from two places: the end-to-end
//! scenarios, which walk deliberate paths, and the fuzz harness, which walks
//! random ones. Keeping them in one file means the two can never drift apart.
//!
//! I1 is stated as an equality, which assumes nobody has made the vault a gift
//! of extra tokens. Neither caller does; `close_escrow`'s sweep is what makes
//! such a gift harmless in production.

use escrow::state::{Escrow, EscrowStatus, Milestone, MilestoneState};

use crate::{Deal, World};

/// Checks the invariants over a sequence of instructions.
///
/// Holding the previous state is what makes I4 checkable: "a terminal milestone
/// never changes again" is a property of a pair of states, not of one.
#[derive(Default)]
pub struct Invariants {
    previous: Option<Escrow>,
}

impl Invariants {
    pub fn new() -> Self {
        Self::default()
    }

    /// Re-reads the escrow and checks everything. Returns the reason on the
    /// first property that fails, so a fuzz failure names the broken invariant.
    pub fn check(&mut self, world: &World, deal: &Deal) -> Result<(), String> {
        // A closed escrow has nothing left to check.
        if !world.account_exists(&deal.escrow) {
            return Ok(());
        }
        let state = world.escrow(&deal.escrow);

        self.vault_matches_the_books(world, deal, &state)?;
        self.no_milestone_pays_out_more_than_it_holds(&state)?;
        self.money_only_reaches_the_two_parties(world, deal, &state)?;
        self.terminal_milestones_never_move(&state)?;
        self.completed_means_finished(&state)?;

        self.previous = Some(state);
        Ok(())
    }

    /// I1: once funded, the vault holds exactly what has not been paid out.
    fn vault_matches_the_books(
        &self,
        world: &World,
        deal: &Deal,
        state: &Escrow,
    ) -> Result<(), String> {
        if state.status == EscrowStatus::Created {
            return Ok(());
        }

        let expected = state.total - state.released - state.refunded;
        let actual = world.balance(&deal.vault);
        if actual != expected {
            return Err(format!(
                "I1: vault holds {actual} but the books say {expected} \
                 (total {}, released {}, refunded {})",
                state.total, state.released, state.refunded
            ));
        }
        Ok(())
    }

    /// I2: no milestone ever pays out more than it was funded with.
    fn no_milestone_pays_out_more_than_it_holds(&self, state: &Escrow) -> Result<(), String> {
        for (index, milestone) in state.live_milestones().iter().enumerate() {
            let paid = milestone.released + milestone.refunded;
            if paid > milestone.amount {
                return Err(format!(
                    "I2: milestone {index} paid out {paid} of {}",
                    milestone.amount
                ));
            }
        }
        Ok(())
    }

    /// I3: everything that left the vault is in the buyer's or the seller's
    /// token account, and nowhere else.
    fn money_only_reaches_the_two_parties(
        &self,
        world: &World,
        deal: &Deal,
        state: &Escrow,
    ) -> Result<(), String> {
        if state.status == EscrowStatus::Created {
            return Ok(());
        }

        let vault = world.balance(&deal.vault);
        let buyer = world.balance(&deal.buyer_token);
        let seller = world.balance(&deal.seller_token);
        if vault + buyer + seller != state.total {
            return Err(format!(
                "I3: {} escrowed but vault {vault} + buyer {buyer} + seller {seller} \
                 accounts for {}",
                state.total,
                vault + buyer + seller
            ));
        }
        Ok(())
    }

    /// I4: a released, resolved or refunded milestone is frozen for good.
    fn terminal_milestones_never_move(&self, state: &Escrow) -> Result<(), String> {
        let Some(previous) = &self.previous else {
            return Ok(());
        };

        for index in 0..previous.milestone_count as usize {
            let was = previous.milestones[index];
            if !was.is_terminal() {
                continue;
            }
            let now = state.milestones[index];
            if !same(&was, &now) {
                return Err(format!(
                    "I4: milestone {index} was {:?} and changed to {:?}",
                    was.state, now.state
                ));
            }
        }
        Ok(())
    }

    /// I5: the escrow is `Completed` exactly when no milestone can move again.
    fn completed_means_finished(&self, state: &Escrow) -> Result<(), String> {
        let all_terminal = state
            .live_milestones()
            .iter()
            .all(|milestone| milestone.is_terminal());
        let completed = state.status == EscrowStatus::Completed;

        match (completed, all_terminal) {
            (true, false) => Err("I5: completed with a milestone still live".to_string()),
            (false, true) => {
                Err("I5: every milestone is terminal but the escrow is not completed".to_string())
            }
            _ => Ok(()),
        }
    }
}

fn same(left: &Milestone, right: &Milestone) -> bool {
    left.state == right.state
        && left.amount == right.amount
        && left.released == right.released
        && left.refunded == right.refunded
        && left.evidence_hash == right.evidence_hash
        && left.delivered_at == right.delivered_at
}

/// Panics with the broken invariant, for tests that want to assert rather than
/// handle the failure.
#[track_caller]
pub fn assert_invariants(world: &World, deal: &Deal) {
    if let Err(reason) = Invariants::new().check(world, deal) {
        panic!("{reason}");
    }
}

/// True when every milestone has reached a terminal state.
pub fn is_finished(state: &Escrow) -> bool {
    state
        .live_milestones()
        .iter()
        .all(|milestone| milestone.state != MilestoneState::Pending && milestone.is_terminal())
}
