#![cfg(test)]
//! Issue #1148: `get_tax_recipient` is a public read for indexers and UIs
//! (#788). Pin its return values and that it is a pure read: no
//! authorisation, no storage writes and no events, checked with whole-ledger
//! snapshots as in `get_job_no_mutation_tests.rs`.

use crate::testutils::EscrowFixture;
use crate::MilestoneEscrowClient;
use soroban_sdk::testutils::Address as _;
use soroban_sdk::{Address, Env};

/// Call `get_tax_recipient` between two whole-ledger snapshots, assert that
/// nothing changed, no event was published and no authorisation was used,
/// and return what it read.
fn read_tax_recipient(env: &Env, escrow: &MilestoneEscrowClient<'_>) -> Option<Address> {
    let before = env.to_ledger_snapshot();
    let recipient = escrow.get_tax_recipient();
    // The test env only keeps events and auths from the latest invocation.
    assert_eq!(
        crate::all_event_tuples(env).len(),
        0,
        "get_tax_recipient publishes no event"
    );
    assert!(env.auths().is_empty(), "get_tax_recipient requires no auth");
    let after = env.to_ledger_snapshot();
    assert_eq!(before, after, "get_tax_recipient mutated the ledger");
    recipient
}

#[test]
fn get_tax_recipient_is_none_before_any_recipient_is_set() {
    let env = Env::default();
    let fx = EscrowFixture::new(&env).milestones(&[1_000]).build();

    assert_eq!(read_tax_recipient(&env, &fx.escrow), None);
}

#[test]
fn get_tax_recipient_returns_the_latest_recipient() {
    let env = Env::default();
    let fx = EscrowFixture::new(&env).milestones(&[1_000]).build();
    let first = Address::generate(&env);
    let second = Address::generate(&env);

    fx.escrow
        .mock_all_auths()
        .set_tax_recipient(&fx.admin, &first);
    assert_eq!(read_tax_recipient(&env, &fx.escrow), Some(first));

    fx.escrow
        .mock_all_auths()
        .set_tax_recipient(&fx.admin, &second);
    assert_eq!(read_tax_recipient(&env, &fx.escrow), Some(second));
}
