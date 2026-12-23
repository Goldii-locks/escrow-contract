#![cfg(test)]
//! Rejection coverage for `escalate_dispute` (#1209).
//!
//! Each test advances the ledger past the dispute timeout so the timeout check
//! cannot mask the rejection under test. The index and status tests also store
//! stale entries so only the guard under test can produce the expected error.

use super::*;
use crate::{DataKey, DisputeInfo, Error, Milestone, MilestoneStatus};
use soroban_sdk::testutils::{Ledger, MockAuth, MockAuthInvoke};
use soroban_sdk::{Address, Env, IntoVal};

const DISPUTED_AT: u64 = 2_000;

fn setup_disputed_escrow(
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
    let (client_addr, freelancer_addr, arbiter_addr, _admin, _token, contract_id, escrow) =
        setup_funded_escrow(env, vec![env, 1_000_i128]);
    escrow.mark_delivered(&freelancer_addr, &0u32);
    env.ledger().set_timestamp(DISPUTED_AT);
    escrow.raise_dispute(&client_addr, &0u32, &dispute_reason_hash(env));
    env.ledger()
        .set_timestamp(DISPUTED_AT + crate::DISPUTE_TIMEOUT_SECONDS);
    (
        client_addr,
        freelancer_addr,
        arbiter_addr,
        contract_id,
        escrow,
    )
}

fn stored_milestone(env: &Env, contract_id: &Address, index: u32) -> Option<Milestone> {
    env.as_contract(contract_id, || {
        env.storage().persistent().get(&DataKey::Milestone(index))
    })
}

fn stored_dispute(env: &Env, contract_id: &Address, index: u32) -> Option<DisputeInfo> {
    env.as_contract(contract_id, || {
        env.storage().persistent().get(&DataKey::DisputeInfo(index))
    })
}

fn assert_milestone_and_dispute_unchanged(
    escrow: &MilestoneEscrowClient<'_>,
    milestone_before: &Milestone,
    dispute_before: &DisputeInfo,
) {
    assert_eq!(&escrow.get_milestone(&0u32), milestone_before);
    assert_eq!(&escrow.get_dispute_info(&0u32), dispute_before);
}

#[test]
fn non_party_callers_get_unauthorized() {
    let env = Env::default();
    let (_, _, arbiter_addr, _, escrow) = setup_disputed_escrow(&env);
    let stranger = Address::generate(&env);
    let milestone_before = escrow.get_milestone(&0u32);
    let dispute_before = escrow.get_dispute_info(&0u32);
    assert_eq!(milestone_before.status, MilestoneStatus::Disputed);

    for caller in [arbiter_addr, stranger] {
        assert_eq!(
            escrow.try_escalate_dispute(&caller, &0u32),
            Err(Ok(Error::Unauthorized))
        );
        assert_milestone_and_dispute_unchanged(&escrow, &milestone_before, &dispute_before);
    }
}

#[test]
fn unfunded_escrow_gets_not_funded() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_000);
    let (client_addr, _freelancer_addr, _arbiter_addr, _admin, _token, _contract_id, escrow) =
        setup_unfunded_escrow(&env, vec![&env, 1_000_i128]);
    env.ledger()
        .set_timestamp(1_000 + crate::DISPUTE_TIMEOUT_SECONDS);
    let milestone_before = escrow.get_milestone(&0u32);
    let dispute_before = escrow.try_get_dispute_info(&0u32);

    assert_eq!(
        escrow.try_escalate_dispute(&client_addr, &0u32),
        Err(Ok(Error::NotFunded))
    );
    assert_eq!(escrow.get_milestone(&0u32), milestone_before);
    assert_eq!(escrow.try_get_dispute_info(&0u32), dispute_before);
}

#[test]
fn out_of_range_index_with_stale_entries_gets_invalid_milestone() {
    let env = Env::default();
    let (client_addr, _, _, contract_id, escrow) = setup_disputed_escrow(&env);
    let count = escrow.milestone_count();
    assert_eq!(count, 1);
    let out_of_range = count;

    // Copy milestone 0 and its dispute record to the out-of-range index, so
    // only the index guard can reject the call.
    let stale_milestone = stored_milestone(&env, &contract_id, 0).unwrap();
    let stale_dispute = stored_dispute(&env, &contract_id, 0).unwrap();
    env.as_contract(&contract_id, || {
        env.storage()
            .persistent()
            .set(&DataKey::Milestone(out_of_range), &stale_milestone);
        env.storage()
            .persistent()
            .set(&DataKey::DisputeInfo(out_of_range), &stale_dispute);
    });

    let milestone_before = escrow.get_milestone(&0u32);
    let dispute_before = escrow.get_dispute_info(&0u32);
    assert_eq!(
        escrow.try_escalate_dispute(&client_addr, &out_of_range),
        Err(Ok(Error::InvalidMilestone))
    );
    assert_milestone_and_dispute_unchanged(&escrow, &milestone_before, &dispute_before);
    assert_eq!(
        stored_milestone(&env, &contract_id, out_of_range),
        Some(stale_milestone)
    );
    assert_eq!(
        stored_dispute(&env, &contract_id, out_of_range),
        Some(stale_dispute)
    );
}

#[test]
fn non_disputed_milestone_with_stale_dispute_info_gets_invalid_status() {
    let env = Env::default();
    let (client_addr, _, _, contract_id, escrow) = setup_disputed_escrow(&env);

    // Restore Delivered directly while keeping the DisputeInfo entry, so only
    // the status guard can reject the call.
    let mut milestone = stored_milestone(&env, &contract_id, 0).unwrap();
    milestone.status = MilestoneStatus::Delivered;
    env.as_contract(&contract_id, || {
        env.storage()
            .persistent()
            .set(&DataKey::Milestone(0u32), &milestone);
    });

    let milestone_before = escrow.get_milestone(&0u32);
    let dispute_before = escrow.get_dispute_info(&0u32);
    assert_eq!(milestone_before.status, MilestoneStatus::Delivered);
    assert_eq!(
        escrow.try_escalate_dispute(&client_addr, &0u32),
        Err(Ok(Error::InvalidStatus))
    );
    assert_milestone_and_dispute_unchanged(&escrow, &milestone_before, &dispute_before);
    assert_eq!(
        escrow.get_milestone(&0u32).status,
        MilestoneStatus::Delivered
    );
}

#[test]
fn client_caller_without_client_auth_fails_auth() {
    let env = Env::default();
    let (client_addr, freelancer_addr, _, contract_id, escrow) = setup_disputed_escrow(&env);
    let milestone_before = escrow.get_milestone(&0u32);
    let dispute_before = escrow.get_dispute_info(&0u32);

    let invoke = MockAuthInvoke {
        contract: &contract_id,
        fn_name: "escalate_dispute",
        args: (client_addr.clone(), 0u32).into_val(&env),
        sub_invokes: &[],
    };
    let result = escrow
        .mock_auths(&[MockAuth {
            address: &freelancer_addr,
            invoke: &invoke,
        }])
        .try_escalate_dispute(&client_addr, &0u32);

    assert!(result.is_err(), "call must fail without the client's auth");
    assert_milestone_and_dispute_unchanged(&escrow, &milestone_before, &dispute_before);
}
