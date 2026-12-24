#![cfg(test)]
//! Issue #1146: the treasury update timelock. `propose_treasury_update`
//! records a pending treasury effective `TREASURY_UPDATE_DELAY_SECONDS`
//! later; `apply_treasury_update` refuses it before then and consumes it
//! after.

use crate::testutils::EscrowFixture;
use crate::{DataKey, Error, PendingTreasury, TreasuryUpdatedEvent, TREASURY_UPDATE_DELAY_SECONDS};
use soroban_sdk::testutils::{Address as _, Ledger};
use soroban_sdk::{symbol_short, Address, Env, FromVal, IntoVal, Val};

fn pending_treasury(env: &Env, contract_id: &Address) -> Option<PendingTreasury> {
    env.as_contract(contract_id, || {
        env.storage().instance().get(&DataKey::PendingTreasury)
    })
}

fn stored_treasury(env: &Env, contract_id: &Address) -> Option<Address> {
    env.as_contract(contract_id, || {
        env.storage().instance().get(&DataKey::Treasury)
    })
}

fn set_time(env: &Env, timestamp: u64) {
    env.ledger().with_mut(|l| l.timestamp = timestamp);
}

/// `treasury` events published by the latest invocation.
fn treasury_events(env: &Env) -> std::vec::Vec<TreasuryUpdatedEvent> {
    let topic: Val = symbol_short!("treasury").into_val(env);
    crate::all_event_tuples(env)
        .iter()
        .filter(|(_, topics, _)| {
            topics
                .get(0)
                .is_some_and(|t| t.get_payload() == topic.get_payload())
        })
        .map(|(_, _, data)| TreasuryUpdatedEvent::from_val(env, data))
        .collect()
}

#[test]
fn treasury_apply_fails_one_second_early_and_succeeds_at_the_delay() {
    let env = Env::default();
    env.mock_all_auths();
    let fx = EscrowFixture::new(&env).milestones(&[1_000]).build();
    let treasury = Address::generate(&env);
    let proposed_at = env.ledger().timestamp();

    fx.escrow.propose_treasury_update(&fx.admin, &treasury);
    assert_eq!(
        pending_treasury(&env, &fx.contract_id),
        Some(PendingTreasury {
            address: treasury.clone(),
            effective_at: proposed_at + TREASURY_UPDATE_DELAY_SECONDS,
        })
    );

    set_time(&env, proposed_at + TREASURY_UPDATE_DELAY_SECONDS - 1);
    assert_eq!(
        fx.escrow.try_apply_treasury_update(&fx.admin),
        Err(Ok(Error::TreasuryUpdateNotReady))
    );
    assert_eq!(stored_treasury(&env, &fx.contract_id), None);

    set_time(&env, proposed_at + TREASURY_UPDATE_DELAY_SECONDS);
    fx.escrow.apply_treasury_update(&fx.admin);
    assert_eq!(stored_treasury(&env, &fx.contract_id), Some(treasury));
}

#[test]
fn treasury_second_proposal_replaces_the_first_and_restarts_the_delay() {
    let env = Env::default();
    env.mock_all_auths();
    let fx = EscrowFixture::new(&env).milestones(&[1_000]).build();
    let first = Address::generate(&env);
    let second = Address::generate(&env);
    let t0 = env.ledger().timestamp();

    fx.escrow.propose_treasury_update(&fx.admin, &first);
    let reproposed_at = t0 + 3 * 24 * 60 * 60;
    set_time(&env, reproposed_at);
    fx.escrow.propose_treasury_update(&fx.admin, &second);
    assert_eq!(
        pending_treasury(&env, &fx.contract_id),
        Some(PendingTreasury {
            address: second.clone(),
            effective_at: reproposed_at + TREASURY_UPDATE_DELAY_SECONDS,
        })
    );

    // The first proposal's deadline no longer counts.
    set_time(&env, t0 + TREASURY_UPDATE_DELAY_SECONDS);
    assert_eq!(
        fx.escrow.try_apply_treasury_update(&fx.admin),
        Err(Ok(Error::TreasuryUpdateNotReady))
    );

    set_time(&env, reproposed_at + TREASURY_UPDATE_DELAY_SECONDS);
    fx.escrow.apply_treasury_update(&fx.admin);
    assert_eq!(stored_treasury(&env, &fx.contract_id), Some(second));
}

#[test]
fn treasury_apply_clears_the_pending_entry_and_a_second_apply_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let fx = EscrowFixture::new(&env).milestones(&[1_000]).build();
    let treasury = Address::generate(&env);

    fx.escrow.propose_treasury_update(&fx.admin, &treasury);
    set_time(
        &env,
        env.ledger().timestamp() + TREASURY_UPDATE_DELAY_SECONDS,
    );
    fx.escrow.apply_treasury_update(&fx.admin);

    assert_eq!(pending_treasury(&env, &fx.contract_id), None);
    assert_eq!(
        fx.escrow.try_apply_treasury_update(&fx.admin),
        Err(Ok(Error::NoPendingTreasuryUpdate))
    );
    assert_eq!(stored_treasury(&env, &fx.contract_id), Some(treasury));
}

#[test]
fn treasury_event_is_emitted_once_on_apply_only() {
    let env = Env::default();
    env.mock_all_auths();
    let fx = EscrowFixture::new(&env).milestones(&[1_000]).build();
    let treasury = Address::generate(&env);

    fx.escrow.propose_treasury_update(&fx.admin, &treasury);
    assert!(
        treasury_events(&env).is_empty(),
        "propose emits no treasury event"
    );

    set_time(
        &env,
        env.ledger().timestamp() + TREASURY_UPDATE_DELAY_SECONDS,
    );
    fx.escrow.apply_treasury_update(&fx.admin);
    assert_eq!(
        treasury_events(&env),
        std::vec![TreasuryUpdatedEvent { treasury }]
    );
}

/// `treas_prp` events published by the latest invocation (#1113).
fn treasury_proposed_events(env: &Env) -> std::vec::Vec<crate::TreasuryProposedEvent> {
    let topic: Val = symbol_short!("treas_prp").into_val(env);
    crate::all_event_tuples(env)
        .iter()
        .filter(|(_, topics, _)| {
            topics
                .get(0)
                .is_some_and(|t| t.get_payload() == topic.get_payload())
        })
        .map(|(_, _, data)| crate::TreasuryProposedEvent::from_val(env, data))
        .collect()
}

#[test]
fn treasury_proposal_and_overwrite_each_emit_treas_prp_with_the_effective_time() {
    let env = Env::default();
    env.mock_all_auths();
    let fx = EscrowFixture::new(&env).milestones(&[1_000]).build();
    let first = Address::generate(&env);
    let second = Address::generate(&env);
    let t0 = env.ledger().timestamp();

    fx.escrow.propose_treasury_update(&fx.admin, &first);
    assert_eq!(
        treasury_proposed_events(&env),
        std::vec![crate::TreasuryProposedEvent {
            treasury: first,
            effective_at: t0 + TREASURY_UPDATE_DELAY_SECONDS,
            proposer: fx.admin.clone(),
        }]
    );

    // An overwrite restarts the clock and must be just as visible.
    let reproposed_at = t0 + 3 * 24 * 60 * 60;
    set_time(&env, reproposed_at);
    fx.escrow.propose_treasury_update(&fx.admin, &second);
    assert_eq!(
        treasury_proposed_events(&env),
        std::vec![crate::TreasuryProposedEvent {
            treasury: second,
            effective_at: reproposed_at + TREASURY_UPDATE_DELAY_SECONDS,
            proposer: fx.admin.clone(),
        }]
    );
}

#[test]
fn treasury_refused_proposal_emits_no_treas_prp() {
    let env = Env::default();
    env.mock_all_auths();
    let fx = EscrowFixture::new(&env).milestones(&[1_000]).build();
    let stranger = Address::generate(&env);

    assert!(fx
        .escrow
        .try_propose_treasury_update(&stranger, &Address::generate(&env))
        .is_err());
    assert!(treasury_proposed_events(&env).is_empty());
}
