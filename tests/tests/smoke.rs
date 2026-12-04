use escrow_tests::{usdc, DealBuilder, World};

#[test]
fn harness_can_run_a_deal() {
    let mut world = World::new();
    let deal = DealBuilder::new().funded(&mut world);

    assert_eq!(world.balance(&deal.vault), deal.total);

    deal.mark_delivered(&mut world, 0).unwrap();
    deal.release(&mut world, 0, usdc(10_000)).unwrap();

    assert_eq!(world.balance(&deal.seller_token), usdc(10_000));
}
