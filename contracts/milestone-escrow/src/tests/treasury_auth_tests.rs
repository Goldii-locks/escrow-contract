#![cfg(test)]
//! Issue #1147: who may propose or apply a treasury update, and the zero
//! address guard on `propose_treasury_update`. Both functions use
//! `require_role(FeeManager)`: the delegate when one is assigned, otherwise
//! the root admin.

use crate::testutils::EscrowFixture;
use crate::{AdminRole, DataKey, Error, PendingTreasury, TREASURY_UPDATE_DELAY_SECONDS};
use soroban_sdk::testutils::{Address as _, Ledger};
use soroban_sdk::{Address, Env};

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

#[test]
fn treasury_auth_non_admin_is_refused_by_propose_and_apply() {
    let env = Env::default();
    env.mock_all_auths();
    let fx = EscrowFixture::new(&env).milestones(&[1_000]).build();
    let stranger = Address::generate(&env);
    let treasury = Address::generate(&env);

    assert_eq!(
        fx.escrow.try_propose_treasury_update(&stranger, &treasury),
        Err(Ok(Error::Unauthorized))
    );
    assert_eq!(pending_treasury(&env, &fx.contract_id), None);

    // A pending update made by the admin still cannot be applied by others.
    fx.escrow.propose_treasury_update(&fx.admin, &treasury);
    env.ledger()
        .with_mut(|l| l.timestamp += TREASURY_UPDATE_DELAY_SECONDS);
    assert_eq!(
        fx.escrow.try_apply_treasury_update(&stranger),
        Err(Ok(Error::Unauthorized))
    );
    assert_eq!(stored_treasury(&env, &fx.contract_id), None);
    assert!(pending_treasury(&env, &fx.contract_id).is_some());
}

#[test]
fn treasury_auth_fee_manager_delegate_is_accepted_and_admin_refused() {
    let env = Env::default();
    env.mock_all_auths();
    let fx = EscrowFixture::new(&env).milestones(&[1_000]).build();
    let fee_manager = Address::generate(&env);
    let treasury = Address::generate(&env);
    fx.escrow
        .set_admin_role(&fx.admin, &AdminRole::FeeManager, &fee_manager);

    // With a delegate assigned, the root admin no longer holds the role.
    assert_eq!(
        fx.escrow.try_propose_treasury_update(&fx.admin, &treasury),
        Err(Ok(Error::Unauthorized))
    );
    fx.escrow.propose_treasury_update(&fee_manager, &treasury);

    env.ledger()
        .with_mut(|l| l.timestamp += TREASURY_UPDATE_DELAY_SECONDS);
    assert_eq!(
        fx.escrow.try_apply_treasury_update(&fx.admin),
        Err(Ok(Error::Unauthorized))
    );
    fx.escrow.apply_treasury_update(&fee_manager);
    assert_eq!(stored_treasury(&env, &fx.contract_id), Some(treasury));
}

#[test]
fn treasury_auth_zero_address_is_rejected_and_nothing_is_stored() {
    let env = Env::default();
    env.mock_all_auths();
    let fx = EscrowFixture::new(&env).milestones(&[1_000]).build();

    for zero in [
        "GAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAWHF",
        "CAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAABSC4",
    ] {
        let zero = Address::from_str(&env, zero);
        assert_eq!(
            fx.escrow.try_propose_treasury_update(&fx.admin, &zero),
            Err(Ok(Error::InvalidAddress))
        );
        assert_eq!(pending_treasury(&env, &fx.contract_id), None);
    }
    assert_eq!(stored_treasury(&env, &fx.contract_id), None);
}
