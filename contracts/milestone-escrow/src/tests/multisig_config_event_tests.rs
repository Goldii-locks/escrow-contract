#![cfg(test)]
//! Event coverage for the multisig signer-set proposal flow (#1214).
//!
//! `propose_multisig_config` publishes exactly one `msigcfgp` event with the
//! acting admin, proposed signer set, threshold and proposal ID.
//! `cancel_multisig_config_proposal` publishes exactly one `msigcfgx` event
//! with the admin and the cancelled proposal ID. Rejected calls publish
//! neither event.

use super::*;
use crate::{Error, MultiSigConfigCancelledEvent, MultiSigConfigProposedEvent};
use soroban_sdk::testutils::EnvTestConfig;
use soroban_sdk::{symbol_short, vec, Env, Symbol, TryFromVal, TryIntoVal, Vec};

fn test_env() -> Env {
    let env = Env::new_with_config(EnvTestConfig {
        capture_snapshot_at_drop: false,
    });
    env.mock_all_auths();
    env
}

struct Setup<'a> {
    admin: Address,
    new: Vec<Address>,
    escrow: MilestoneEscrowClient<'a>,
}

/// Funded escrow with a 2-of-3 multisig regime, plus a fresh 2-of-2 set to
/// rotate to.
fn setup(env: &Env) -> Setup<'_> {
    let (_, _, _, admin, _, _, escrow) = setup_funded_escrow(env, vec![env, 1_000_i128]);
    let old = vec![
        env,
        Address::generate(env),
        Address::generate(env),
        Address::generate(env),
    ];
    escrow.multisig_approval_init(&admin, &old, &2);
    let new = vec![env, Address::generate(env), Address::generate(env)];
    Setup { admin, new, escrow }
}

fn event_count(env: &Env, topic: Symbol) -> usize {
    crate::all_event_tuples(env)
        .into_iter()
        .filter(|(_, topics, _)| {
            topics.len() == 1
                && topics
                    .get(0)
                    .and_then(|t| Symbol::try_from_val(env, &t).ok())
                    == Some(topic.clone())
        })
        .count()
}

/// Return the payload of the only event with `topic`, asserting that the topic
/// is first in the topics vector and that exactly one such event was emitted.
fn single_event_data(env: &Env, topic: Symbol) -> soroban_sdk::Val {
    let matching: std::vec::Vec<_> = crate::all_event_tuples(env)
        .into_iter()
        .filter(|(_, topics, _)| {
            topics.len() == 1
                && topics
                    .get(0)
                    .and_then(|t| Symbol::try_from_val(env, &t).ok())
                    == Some(topic.clone())
        })
        .collect();
    assert_eq!(
        matching.len(),
        1,
        "expected exactly one event for topic {:?}",
        topic
    );
    let (_, topics, data) = matching.into_iter().next().unwrap();
    let actual: Symbol = topics.get(0).unwrap().try_into_val(env).unwrap();
    assert_eq!(actual, topic);
    data
}

#[test]
fn propose_emits_exactly_one_msigcfgp_with_every_field_checked() {
    let env = test_env();
    let s = setup(&env);

    let id = s.escrow.propose_multisig_config(&s.admin, &s.new, &2);

    assert_eq!(event_count(&env, symbol_short!("msigcfgp")), 1);
    assert_eq!(event_count(&env, symbol_short!("msigcfgx")), 0);
    let data = single_event_data(&env, symbol_short!("msigcfgp"));
    let payload: MultiSigConfigProposedEvent = data.try_into_val(&env).unwrap();
    assert_eq!(
        payload,
        MultiSigConfigProposedEvent {
            admin: s.admin.clone(),
            signers: s.new.clone(),
            threshold: 2,
            proposal_id: id,
        }
    );
}

#[test]
fn rejected_propose_emits_no_msigcfgp() {
    let env = test_env();
    let s = setup(&env);

    assert_eq!(
        s.escrow.try_propose_multisig_config(&s.admin, &s.new, &3),
        Err(Ok(Error::MultiSigInvalidThreshold))
    );
    assert_eq!(event_count(&env, symbol_short!("msigcfgp")), 0);
    assert_eq!(s.escrow.get_pending_multisig_config(), None);
}

#[test]
fn cancel_emits_exactly_one_msigcfgx_with_payload() {
    let env = test_env();
    let s = setup(&env);

    let id = s.escrow.propose_multisig_config(&s.admin, &s.new, &2);
    s.escrow.cancel_multisig_config_proposal(&s.admin);

    assert_eq!(event_count(&env, symbol_short!("msigcfgx")), 1);
    let data = single_event_data(&env, symbol_short!("msigcfgx"));
    let payload: MultiSigConfigCancelledEvent = data.try_into_val(&env).unwrap();
    assert_eq!(
        payload,
        MultiSigConfigCancelledEvent {
            admin: s.admin.clone(),
            proposal_id: id,
        }
    );
    assert_eq!(s.escrow.get_pending_multisig_config(), None);
}

#[test]
fn cancel_without_pending_proposal_emits_no_msigcfgx() {
    let env = test_env();
    let s = setup(&env);

    assert_eq!(
        s.escrow.try_cancel_multisig_config_proposal(&s.admin),
        Err(Ok(Error::NoPendingMultiSigConfig))
    );
    assert_eq!(event_count(&env, symbol_short!("msigcfgx")), 0);
}
