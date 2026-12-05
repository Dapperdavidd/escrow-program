//! Compute units per instruction, measured against the real program in LiteSVM.
//!
//! Each instruction is measured on its own, after setting up exactly the state
//! it needs, and the figure reported is the units the transaction consumed.
//!
//! ## Why the figures are stable
//!
//! `create_escrow` derives both PDAs on chain with Anchor's `bump` and no
//! explicit value, so the program loops over `create_program_address` until it
//! finds the canonical bump. How many times round that loop it goes depends on
//! the buyer's public key, which with random keypairs moved the measurement by
//! up to 1,500 units a run — a 10% spread on `create_escrow`, wide enough to
//! trip the regression check on its own. So these run against
//! `World::deterministic`, whose addresses are the same every time.
//!
//! Each instruction is still measured more than once, and the spread is
//! printed. It should always be zero; anything else means non-determinism has
//! crept back in and the baseline cannot be trusted.
//!
//! ## Usage
//!
//! ```text
//! cargo run -p escrow-bench               # measure and print a table
//! cargo run -p escrow-bench -- --check    # fail on a regression over 10%
//! cargo run -p escrow-bench -- --update   # rewrite baseline.json
//! cargo run -p escrow-bench -- --markdown # the table for the README
//! ```

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;

use escrow_tests::{Deal, DealBuilder, World};
use litesvm::types::TransactionResult;

/// Measurements per instruction. The world is deterministic, so this is a
/// check that the figures really do repeat rather than a way to average noise.
const REPETITIONS: usize = 3;

/// How far an instruction may drift before CI fails, as agreed in the README.
const TOLERANCE: f64 = 0.10;

/// The deal every measurement runs against. Compute cost depends on it —
/// `refund_expired` in particular loops over the milestones — so it is recorded
/// in the baseline and should not be changed without re-baselining.
const DEAL_SHAPE: &str =
    "3 milestones (10,000 / 8,000 / 7,000 USDC), 30-day deadline, 7-day review window";

fn baseline_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("baseline.json")
}

/// Pulls the compute units off a transaction that is expected to succeed.
fn units(result: TransactionResult) -> u64 {
    match result {
        Ok(metadata) => metadata.compute_units_consumed,
        Err(failure) => panic!(
            "the benchmarked instruction failed: {:?}\nlogs:\n{}",
            failure.err,
            failure.meta.logs.join("\n")
        ),
    }
}

fn funded(world: &mut World) -> Deal {
    DealBuilder::new().funded(world)
}

// One function per instruction. Each sets up the state that instruction needs,
// then builds and sends only the instruction being measured.

fn create_escrow(world: &mut World) -> u64 {
    let builder = DealBuilder::new();
    let instruction = builder.create_ix(world);
    units(world.send(&[instruction]))
}

fn fund(world: &mut World) -> u64 {
    let deal = DealBuilder::new().create(world);
    let instruction = deal.fund_ix(world, &world.buyer, &deal.buyer_token);
    units(world.send(&[instruction]))
}

fn cancel_unfunded(world: &mut World) -> u64 {
    let deal = DealBuilder::new().create(world);
    let instruction = deal.cancel_ix(world, &world.buyer);
    units(world.send(&[instruction]))
}

fn mark_delivered(world: &mut World) -> u64 {
    let deal = funded(world);
    let instruction = deal.mark_delivered_ix(&world.seller, 0, [1u8; 32]);
    units(world.send(&[instruction]))
}

fn release(world: &mut World) -> u64 {
    let deal = funded(world);
    deal.mark_delivered(world, 0).expect("delivery should mark");
    let instruction = deal.release_ix(world, &world.buyer, &deal.seller_token, 0, deal.amounts[0]);
    units(world.send(&[instruction]))
}

fn claim_after_review(world: &mut World) -> u64 {
    let deal = funded(world);
    deal.mark_delivered(world, 0).expect("delivery should mark");
    deal.warp_past_review(world);
    let instruction = deal.claim_ix(world, &world.seller, &deal.seller_token, 0);
    units(world.send(&[instruction]))
}

fn open_dispute(world: &mut World) -> u64 {
    let deal = funded(world);
    let instruction = deal.open_dispute_ix(&world.buyer, 0);
    units(world.send(&[instruction]))
}

fn resolve_dispute(world: &mut World) -> u64 {
    let deal = funded(world);
    deal.open_dispute(world, 0).expect("dispute should open");
    // A 70/30 split, so both transfers happen and the cost is the worst case.
    let seller_amount = deal.amounts[0] / 10 * 7;
    let instruction = deal.resolve_ix(
        world,
        &world.arbiter,
        &deal.buyer_token,
        &deal.seller_token,
        0,
        seller_amount,
    );
    units(world.send(&[instruction]))
}

fn refund_expired(world: &mut World) -> u64 {
    let deal = funded(world);
    deal.warp_past_deadline(world);
    let instruction = deal.refund_ix(world, &deal.buyer_token);
    units(world.send(&[instruction]))
}

fn close_escrow(world: &mut World) -> u64 {
    let deal = funded(world);
    for (index, amount) in deal.amounts.clone().iter().enumerate() {
        deal.release(world, index as u8, *amount)
            .expect("release should succeed");
    }
    let instruction = deal.close_ix(world, &world.buyer);
    units(world.send(&[instruction]))
}

/// Sets up the state one instruction needs, sends it, and returns what it cost.
type Case = fn(&mut World) -> u64;

/// In the order the README lists them, which is lifecycle order rather than
/// alphabetical.
const CASES: &[(&str, Case)] = &[
    ("create_escrow", create_escrow),
    ("fund", fund),
    ("cancel_unfunded", cancel_unfunded),
    ("mark_delivered", mark_delivered),
    ("release", release),
    ("claim_after_review", claim_after_review),
    ("open_dispute", open_dispute),
    ("resolve_dispute", resolve_dispute),
    ("refund_expired", refund_expired),
    ("close_escrow", close_escrow),
];

struct Measurement {
    name: &'static str,
    median: u64,
    low: u64,
    high: u64,
}

fn measure() -> Vec<Measurement> {
    CASES
        .iter()
        .map(|(name, case)| {
            let mut runs: Vec<u64> = (0..REPETITIONS)
                .map(|_| {
                    // A fresh world per run so nothing carries over, and a
                    // deterministic one so the addresses — and therefore the
                    // bump derivations — are identical every time.
                    let mut world = World::deterministic();
                    case(&mut world)
                })
                .collect();
            runs.sort_unstable();
            Measurement {
                name,
                median: runs[runs.len() / 2],
                low: runs[0],
                high: runs[runs.len() - 1],
            }
        })
        .collect()
}

fn load_baseline() -> Option<BTreeMap<String, u64>> {
    let text = std::fs::read_to_string(baseline_path()).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    let table = value.get("compute_units")?.as_object()?;
    Some(
        table
            .iter()
            .filter_map(|(k, v)| v.as_u64().map(|n| (k.clone(), n)))
            .collect(),
    )
}

fn write_baseline(measurements: &[Measurement]) -> std::io::Result<()> {
    let units: serde_json::Map<String, serde_json::Value> = measurements
        .iter()
        .map(|m| (m.name.to_string(), serde_json::json!(m.median)))
        .collect();

    let document = serde_json::json!({
        "note": "Compute units per instruction, measured against the real program in \
                 LiteSVM with deterministic keypairs. Regenerate with \
                 `cargo run -p escrow-bench -- --update`.",
        "deal": DEAL_SHAPE,
        "repetitions": REPETITIONS,
        "tolerance": TOLERANCE,
        "compute_units": units,
    });

    let mut text = serde_json::to_string_pretty(&document)?;
    text.push('\n');
    std::fs::write(baseline_path(), text)
}

fn print_table(measurements: &[Measurement], baseline: Option<&BTreeMap<String, u64>>) {
    println!("Deal: {DEAL_SHAPE}");
    println!("Median of {REPETITIONS} runs against a deterministic world.\n");
    println!(
        "{:<20} {:>9} {:>17} {:>12}",
        "instruction", "units", "spread", "vs baseline"
    );
    for m in measurements {
        let spread = format!("{} - {}", m.low, m.high);
        let drift = match baseline.and_then(|b| b.get(m.name)) {
            Some(&was) if was > 0 => {
                let delta = (m.median as f64 - was as f64) / was as f64 * 100.0;
                format!("{delta:+.1}%")
            }
            Some(_) => "-".to_string(),
            None => "new".to_string(),
        };
        println!(
            "{:<20} {:>9} {:>17} {:>12}",
            m.name, m.median, spread, drift
        );
    }
}

fn print_markdown(measurements: &[Measurement]) {
    println!("| Instruction | Compute units |");
    println!("| --- | --- |");
    for m in measurements {
        println!("| `{}` | {} |", m.name, m.median);
    }
}

/// Compares against the baseline and reports every instruction that drifted
/// past the tolerance. An improvement past the tolerance is reported too: it is
/// good news, but it means the baseline is stale.
fn check(measurements: &[Measurement]) -> bool {
    let Some(baseline) = load_baseline() else {
        eprintln!(
            "FAIL: no baseline at {}. Create one with `--update`.",
            baseline_path().display()
        );
        return false;
    };

    let mut regressions = Vec::new();
    let mut improvements = Vec::new();
    let mut missing = Vec::new();

    for m in measurements {
        match baseline.get(m.name) {
            None => missing.push(m.name),
            Some(&0) => missing.push(m.name),
            Some(&was) => {
                let delta = (m.median as f64 - was as f64) / was as f64;
                if delta > TOLERANCE {
                    regressions.push((m.name, was, m.median, delta));
                } else if delta < -TOLERANCE {
                    improvements.push((m.name, was, m.median, delta));
                }
            }
        }
    }

    let gone: Vec<&String> = baseline
        .keys()
        .filter(|name| !CASES.iter().any(|(case, _)| case == name))
        .collect();

    for (name, was, now, delta) in &regressions {
        println!(
            "REGRESSION {name}: {was} -> {now} ({:+.1}%, over the {:.0}% limit)",
            delta * 100.0,
            TOLERANCE * 100.0
        );
    }
    for (name, was, now, delta) in &improvements {
        println!(
            "IMPROVED {name}: {was} -> {now} ({:+.1}%). Re-baseline with `--update`.",
            delta * 100.0
        );
    }
    for name in &missing {
        println!("MISSING {name}: not in the baseline. Re-baseline with `--update`.");
    }
    for name in &gone {
        println!("STALE {name}: in the baseline but no longer benchmarked.");
    }

    let ok = regressions.is_empty() && improvements.is_empty() && missing.is_empty();
    if ok {
        println!(
            "Compute units within {:.0}% of the baseline.",
            TOLERANCE * 100.0
        );
    }
    ok
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = args.first().map(String::as_str);

    let measurements = measure();

    match mode {
        Some("--markdown") => {
            print_markdown(&measurements);
            ExitCode::SUCCESS
        }
        Some("--update") => {
            // Read the old baseline first, so the table shows what re-baselining
            // actually changed rather than comparing against what was just
            // written.
            let previous = load_baseline();
            if let Err(error) = write_baseline(&measurements) {
                eprintln!("could not write the baseline: {error}");
                return ExitCode::FAILURE;
            }
            print_table(&measurements, previous.as_ref());
            println!("\nWrote {}.", baseline_path().display());
            ExitCode::SUCCESS
        }
        Some("--check") => {
            print_table(&measurements, load_baseline().as_ref());
            println!();
            if check(&measurements) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Some(other) => {
            eprintln!("unknown option {other}. Try --check, --update or --markdown.");
            ExitCode::FAILURE
        }
        None => {
            print_table(&measurements, load_baseline().as_ref());
            ExitCode::SUCCESS
        }
    }
}
