use escrow_fuzz::{plan, run};
use proptest::prelude::*;

proptest! {
    // 128 cases of up to 24 instructions each keeps a local run under a
    // minute. CI raises it with PROPTEST_CASES, which proptest reads itself.
    #![proptest_config(ProptestConfig {
        cases: 128,
        max_shrink_iters: 2_000,
        ..ProptestConfig::default()
    })]

    #[test]
    fn invariants_hold_over_random_instruction_sequences(plan in plan()) {
        if let Err(reason) = run(&plan) {
            return Err(TestCaseError::fail(reason));
        }
    }
}
