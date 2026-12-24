#![cfg(test)]
//! Issue #1115: `cancel_treasury_update` withdraws a pending treasury
//! proposal before its timelock elapses.

use crate::testutils::EscrowFixture;
use crate::{
    AdminRole, DataKey, Error, PendingTreasury, TreasuryUpdateCancelledEvent,
    TREASURY_UPDATE_DELAY_SECONDS,
};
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

/// `treascxl` events published by the latest invocation.
fn cancel_events(env: &Env) -> std::vec::Vec<TreasuryUpdateCancelledEvent> {
    let topic: Val = symbol_short!("treascxl").into_val(env);
    crate::all_event_tuples(env)
        .iter()
        .filter(|(_, topics, _)| {
            topics
                .get(0)
                .is_some_and(|t| t.get_payload() == topic.get_payload())
        })
        .map(|(_, _, data)| TreasuryUpdateCancelledEvent::from_val(env, data))
        .collect()
}

#[test]
fn cancel_treasury_update_clears_pending_proposal_and_emits_event() {
    let env = Env::default();
    env.mock_all_auths();
    let fx = EscrowFixture::new(&env).milestones(&[1_000]).build();
    let treasury = Address::generate(&env);

    fx.escrow.propose_treasury_update(&fx.admin, &treasury);
    assert!(pending_treasury(&env, &fx.contract_id).is_some());
    assert!(cancel_events(&env).is_empty());

    fx.escrow.cancel_treasury_update(&fx.admin);
    assert_eq!(
        cancel_events(&env),
        std::vec![TreasuryUpdateCancelledEvent {
            admin: fx.admin.clone(),
            treasury,
        }]
    );

    assert_eq!(pending_treasury(&env, &fx.contract_id), None);
    assert_eq!(stored_treasury(&env, &fx.contract_id), None);
}

#[test]
fn apply_after_cancel_fails_with_no_pending_treasury_update() {
    let env = Env::default();
    env.mock_all_auths();
    let fx = EscrowFixture::new(&env).milestones(&[1_000]).build();
    let treasury = Address::generate(&env);

    fx.escrow.propose_treasury_update(&fx.admin, &treasury);
    fx.escrow.cancel_treasury_update(&fx.admin);

    env.ledger()
        .with_mut(|l| l.timestamp += TREASURY_UPDATE_DELAY_SECONDS);
    assert_eq!(
        fx.escrow.try_apply_treasury_update(&fx.admin),
        Err(Ok(Error::NoPendingTreasuryUpdate))
    );
    assert_eq!(pending_treasury(&env, &fx.contract_id), None);
    assert_eq!(stored_treasury(&env, &fx.contract_id), None);
}

#[test]
fn cancel_treasury_update_with_nothing_pending_returns_specific_error() {
    let env = Env::default();
    env.mock_all_auths();
    let fx = EscrowFixture::new(&env).milestones(&[1_000]).build();

    assert_eq!(
        fx.escrow.try_cancel_treasury_update(&fx.admin),
        Err(Ok(Error::NoPendingTreasuryUpdate))
    );
    assert!(cancel_events(&env).is_empty());
}

#[test]
fn cancel_treasury_update_stranger_is_refused_and_keeps_pending() {
    let env = Env::default();
    env.mock_all_auths();
    let fx = EscrowFixture::new(&env).milestones(&[1_000]).build();
    let stranger = Address::generate(&env);
    let treasury = Address::generate(&env);

    fx.escrow.propose_treasury_update(&fx.admin, &treasury);
    assert_eq!(
        fx.escrow.try_cancel_treasury_update(&stranger),
        Err(Ok(Error::Unauthorized))
    );
    assert!(pending_treasury(&env, &fx.contract_id).is_some());
    assert!(cancel_events(&env).is_empty());
}

#[test]
fn cancel_treasury_update_fee_manager_delegate_is_accepted_and_admin_refused() {
    let env = Env::default();
    env.mock_all_auths();
    let fx = EscrowFixture::new(&env).milestones(&[1_000]).build();
    let fee_manager = Address::generate(&env);
    let treasury = Address::generate(&env);
    fx.escrow
        .set_admin_role(&fx.admin, &AdminRole::FeeManager, &fee_manager);

    fx.escrow.propose_treasury_update(&fee_manager, &treasury);
    assert_eq!(
        fx.escrow.try_cancel_treasury_update(&fx.admin),
        Err(Ok(Error::Unauthorized))
    );
    assert!(pending_treasury(&env, &fx.contract_id).is_some());

    fx.escrow.cancel_treasury_update(&fee_manager);
    assert_eq!(
        cancel_events(&env),
        std::vec![TreasuryUpdateCancelledEvent {
            admin: fee_manager,
            treasury,
        }]
    );
    assert_eq!(pending_treasury(&env, &fx.contract_id), None);
}
