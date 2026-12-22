//! A dispute can sit open for a long time, so the entries it depends on must
//! have their TTL extended when they are written, not only the milestone.

use super::*;
use crate::{DataKey, TTL_EXTEND_TO, TTL_THRESHOLD};
use soroban_sdk::testutils::storage::Persistent as _;

fn ttl(env: &Env, escrow: &MilestoneEscrowClient<'_>, key: &DataKey) -> u32 {
    env.as_contract(&escrow.address, || env.storage().persistent().get_ttl(key))
}

fn disputed_escrow(env: &Env) -> (Address, Address, Address, MilestoneEscrowClient<'_>) {
    env.mock_all_auths();
    env.ledger().set_timestamp(1_000);
    let (client_addr, freelancer_addr, arbiter_addr, _, _, _, escrow) =
        setup_funded_escrow(env, vec![env, 1_000_i128]);
    escrow.mark_delivered(&freelancer_addr, &0);
    escrow.raise_dispute(&client_addr, &0, &dispute_reason_hash(env));
    (client_addr, freelancer_addr, arbiter_addr, escrow)
}

#[test]
fn raise_dispute_extends_dispute_info_and_baseline_ttl() {
    let env = Env::default();
    let (_, _, _, escrow) = disputed_escrow(&env);

    assert!(ttl(&env, &escrow, &DataKey::DisputeInfo(0)) >= TTL_EXTEND_TO);
    assert!(ttl(&env, &escrow, &DataKey::WindowPauseBaseline(0)) >= TTL_EXTEND_TO);
}

#[test]
fn mark_delivered_extends_window_pause_baseline_ttl() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_000);
    let (_, freelancer_addr, _, _, _, _, escrow) =
        setup_funded_escrow(&env, vec![&env, 1_000_i128]);
    escrow.mark_delivered(&freelancer_addr, &0);

    assert!(ttl(&env, &escrow, &DataKey::WindowPauseBaseline(0)) >= TTL_EXTEND_TO);
}

#[test]
fn submit_evidence_extends_dispute_info_ttl() {
    let env = Env::default();
    let (client_addr, _, _, escrow) = disputed_escrow(&env);

    let sequence = env.ledger().sequence();
    // Age the entry until its remaining TTL is below the extension threshold.
    env.ledger()
        .set_sequence_number(sequence + TTL_EXTEND_TO - TTL_THRESHOLD / 2);
    assert!(ttl(&env, &escrow, &DataKey::DisputeInfo(0)) < TTL_EXTEND_TO);

    escrow.submit_evidence(&client_addr, &0, &BytesN::from_array(&env, &[7; 32]));
    assert!(ttl(&env, &escrow, &DataKey::DisputeInfo(0)) >= TTL_EXTEND_TO);
}

#[test]
fn resolve_dispute_succeeds_after_long_idle_period() {
    let env = Env::default();
    let (_, _, arbiter_addr, escrow) = disputed_escrow(&env);

    let sequence = env.ledger().sequence();
    env.ledger().set_sequence_number(sequence + 100_000);
    env.ledger().set_timestamp(1_000 + 7 * 24 * 60 * 60);

    escrow.resolve_dispute(&arbiter_addr, &0, &true, &decision_hash(&env));
    assert!(escrow.try_get_dispute_info(&0).is_err());
}
