#![cfg(test)]
//! Tests for the `get_owed` getter: it reports credited-but-unwithdrawn funds
//! and, like `get_reputation`, never mutates the ledger.

use super::pull_withdraw_tests::setup_revocable_escrow;
use crate::MilestoneEscrowClient;
use soroban_sdk::testutils::{Address as _, Ledger as _};
use soroban_sdk::{Address, Env};

/// Snapshot the ledger, call `get_owed`, snapshot again, and assert the
/// ledger is unchanged and no event was published.
fn assert_read_only(env: &Env, escrow: &MilestoneEscrowClient<'_>, address: &Address) -> i128 {
    let before = env.to_ledger_snapshot();
    let value = escrow.get_owed(address);
    assert_eq!(
        crate::all_event_tuples(env).len(),
        0,
        "get_owed publishes no event"
    );
    let after = env.to_ledger_snapshot();
    assert_eq!(before, after, "get_owed mutated the ledger");
    value
}

#[test]
fn get_owed_is_zero_without_credit() {
    let env = Env::default();
    env.mock_all_auths();
    let (client_addr, freelancer_addr, _, _, client, _) = setup_revocable_escrow(&env);

    for address in [client_addr, freelancer_addr, Address::generate(&env)] {
        assert_eq!(assert_read_only(&env, &client, &address), 0);
    }
}

#[test]
fn get_owed_reports_failed_payout_and_clears_after_withdraw() {
    let env = Env::default();
    env.mock_all_auths();
    let (client_addr, freelancer_addr, token_admin, _, client, _) = setup_revocable_escrow(&env);

    client.mark_delivered(&freelancer_addr, &0u32);
    token_admin.set_authorized(&freelancer_addr, &false);
    client.approve_milestone(&client_addr, &0u32);

    assert_eq!(client.get_owed(&freelancer_addr), 1_000);
    assert_eq!(client.get_owed(&client_addr), 0);

    token_admin.set_authorized(&freelancer_addr, &true);
    client.withdraw(&freelancer_addr);
    assert_eq!(client.get_owed(&freelancer_addr), 0);
}

#[test]
fn get_owed_does_not_mutate_ledger_or_extend_ttl() {
    let env = Env::default();
    env.mock_all_auths();
    let (client_addr, freelancer_addr, token_admin, _, client, _) = setup_revocable_escrow(&env);

    client.mark_delivered(&freelancer_addr, &0u32);
    token_admin.set_authorized(&freelancer_addr, &false);
    client.approve_milestone(&client_addr, &0u32);

    assert_eq!(assert_read_only(&env, &client, &freelancer_addr), 1_000);

    // Advance the ledger so any TTL bump would move a live-until ledger.
    let sequence = env.ledger().sequence();
    env.ledger().set_sequence_number(sequence + 1_000);
    assert_eq!(assert_read_only(&env, &client, &freelancer_addr), 1_000);
}
