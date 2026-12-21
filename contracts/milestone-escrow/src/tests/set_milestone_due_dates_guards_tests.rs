#![cfg(test)]
//! Rejection coverage for `set_milestone_due_dates` (issue #1210).
//!
//! Covers a caller other than the stored client, a call with the client's auth
//! missing, a call after the freelancer accepted, and lists shorter or longer
//! than the milestone count. Each rejected call must return its exact error,
//! publish no `duedates` event and leave the stored due dates unchanged.
//!
//! Note: the host keeps events for the most recent top-level invocation only.
//! Each test therefore reads the events immediately after the call under test
//! and before any other contract call (such as a due-date read).

use super::*;
use crate::{Error, MilestoneEscrow, MilestoneEscrowClient};
use soroban_sdk::testutils::{Ledger, MockAuth, MockAuthInvoke};
use soroban_sdk::{symbol_short, vec, Address, Env, IntoVal, Symbol, TryIntoVal, Vec};

const INITIAL_DUE_AT: u64 = 10_000;

/// An initialized, unfunded, unaccepted escrow with two milestones and the
/// initial due dates `[INITIAL_DUE_AT, 0]` already stored.
fn setup(
    env: &Env,
) -> (
    Address,
    Address,
    Address,
    Address,
    MilestoneEscrowClient<'_>,
) {
    env.mock_all_auths();
    env.ledger().set_timestamp(1_000);
    let admin = Address::generate(env);
    let client = Address::generate(env);
    let freelancer = Address::generate(env);
    let arbiter = Address::generate(env);
    let token = env
        .register_stellar_asset_contract_v2(admin.clone())
        .address();
    let amounts: Vec<i128> = vec![env, 400, 600];
    let contract_id = env.register(MilestoneEscrow, ());
    let escrow = MilestoneEscrowClient::new(env, &contract_id);
    escrow.initialize(
        &admin,
        &client,
        &freelancer,
        &arbiter,
        &token,
        &604_800u64,
        &amounts,
        &crate::spec_hashes_for(&amounts),
    );
    escrow.set_milestone_due_dates(&client, &vec![env, INITIAL_DUE_AT, 0]);
    (contract_id, client, freelancer, arbiter, escrow)
}

/// Number of `duedates` events in the most recent top-level invocation.
fn duedates_event_count(env: &Env) -> usize {
    crate::all_event_tuples(env)
        .into_iter()
        .filter(|(_, topics, _)| {
            let first: Option<Symbol> = topics.get(0).and_then(|t| t.try_into_val(env).ok());
            first.as_ref() == Some(&symbol_short!("duedates"))
        })
        .count()
}

fn assert_due_dates_unchanged(escrow: &MilestoneEscrowClient<'_>) {
    assert_eq!(escrow.get_milestone_due_at(&0), INITIAL_DUE_AT);
    assert_eq!(escrow.get_milestone_due_at(&1), 0);
}

/// The freelancer, the arbiter and a fresh address each get `Unauthorized`;
/// no `duedates` event is published and due dates stay unchanged.
#[test]
fn due_dates_non_client_callers_get_unauthorized() {
    let env = Env::default();
    let (_, client, freelancer, arbiter, escrow) = setup(&env);
    let stranger = Address::generate(&env);
    let requested = vec![&env, 20_000u64, 0];

    for caller in [freelancer, arbiter, stranger] {
        assert_eq!(
            escrow.try_set_milestone_due_dates(&caller, &requested),
            Err(Ok(Error::Unauthorized))
        );
        assert_eq!(
            duedates_event_count(&env),
            0,
            "rejected call must not publish duedates"
        );
        assert_due_dates_unchanged(&escrow);
    }
    // The valid client call made during setup did store the initial dates.
    let _ = client;
}

/// Naming the client without the client's authorization fails at the host
/// auth check even when the freelancer signed; no `duedates` event is
/// published and the state stays intact.
#[test]
fn due_dates_missing_client_auth_fails() {
    let env = Env::default();
    let (contract_id, client, freelancer, _, escrow) = setup(&env);
    let requested = vec![&env, 20_000u64, 0];

    let invoke = MockAuthInvoke {
        contract: &contract_id,
        fn_name: "set_milestone_due_dates",
        args: (client.clone(), requested.clone()).into_val(&env),
        sub_invokes: &[],
    };
    let result = escrow
        .mock_auths(&[MockAuth {
            address: &freelancer,
            invoke: &invoke,
        }])
        .try_set_milestone_due_dates(&client, &requested);
    assert!(result.is_err(), "call must fail without the client's auth");
    assert_eq!(
        duedates_event_count(&env),
        0,
        "failed auth call must not publish duedates"
    );
    assert_due_dates_unchanged(&escrow);
}

/// Once the freelancer accepted the job, the client gets `InvalidStatus`; no
/// `duedates` event is published and due dates stay unchanged.
#[test]
fn due_dates_after_freelancer_acceptance_get_invalid_status() {
    let env = Env::default();
    let (_, client, freelancer, _, escrow) = setup(&env);
    escrow.accept_job(&freelancer);
    let requested = vec![&env, 20_000u64, 0];

    assert_eq!(
        escrow.try_set_milestone_due_dates(&client, &requested),
        Err(Ok(Error::InvalidStatus))
    );
    assert_eq!(
        duedates_event_count(&env),
        0,
        "rejected call must not publish duedates"
    );
    assert_due_dates_unchanged(&escrow);
}

/// A list one element shorter and one element longer than `milestone_count`
/// gives `InvalidAmount`; no `duedates` event is published and due dates stay
/// unchanged.
#[test]
fn due_dates_wrong_length_lists_get_invalid_amount() {
    let env = Env::default();
    let (_, client, _, _, escrow) = setup(&env);
    let shorter = vec![&env, 20_000u64];
    let longer = vec![&env, 20_000u64, 0, 30_000u64];

    for requested in [shorter, longer] {
        assert_eq!(
            escrow.try_set_milestone_due_dates(&client, &requested),
            Err(Ok(Error::InvalidAmount))
        );
        assert_eq!(
            duedates_event_count(&env),
            0,
            "rejected call must not publish duedates"
        );
        assert_due_dates_unchanged(&escrow);
    }
}
