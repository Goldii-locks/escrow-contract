#![cfg(test)]
//! Issues #1114 and #1116: the treasury getters (`get_treasury`,
//! `get_pending_treasury`, and their copies in `get_escrow_state`) and the
//! dedicated `apply_treasury_update` errors.

use crate::testutils::EscrowFixture;
use crate::{Error, PendingTreasury, TREASURY_UPDATE_DELAY_SECONDS};
use soroban_sdk::testutils::{Address as _, Ledger};
use soroban_sdk::{Address, Env};

#[test]
fn get_treasury_falls_back_to_the_admin_before_any_update() {
    let env = Env::default();
    env.mock_all_auths();
    let fx = EscrowFixture::new(&env).milestones(&[1_000]).build();

    assert_eq!(fx.escrow.get_treasury(), fx.admin);
    assert_eq!(fx.escrow.get_pending_treasury(), None);
    let state = fx.escrow.get_escrow_state();
    assert_eq!(state.treasury, fx.admin);
    assert_eq!(state.pending_treasury, None);
    assert_eq!(state.pending_treasury_effective_at, None);
}

#[test]
fn get_pending_treasury_reports_a_proposal_and_get_treasury_the_applied_value() {
    let env = Env::default();
    env.mock_all_auths();
    let fx = EscrowFixture::new(&env).milestones(&[1_000]).build();
    let treasury = Address::generate(&env);

    fx.escrow.propose_treasury_update(&fx.admin, &treasury);
    let expected = PendingTreasury {
        address: treasury.clone(),
        effective_at: env.ledger().timestamp() + TREASURY_UPDATE_DELAY_SECONDS,
    };
    assert_eq!(fx.escrow.get_pending_treasury(), Some(expected.clone()));
    // Still the fallback until the proposal is applied.
    assert_eq!(fx.escrow.get_treasury(), fx.admin);
    let state = fx.escrow.get_escrow_state();
    assert_eq!(state.pending_treasury, Some(expected.address));
    assert_eq!(
        state.pending_treasury_effective_at,
        Some(expected.effective_at)
    );
    assert_eq!(state.treasury, fx.admin);

    env.ledger()
        .with_mut(|l| l.timestamp += TREASURY_UPDATE_DELAY_SECONDS);
    fx.escrow.apply_treasury_update(&fx.admin);

    assert_eq!(fx.escrow.get_treasury(), treasury);
    assert_eq!(fx.escrow.get_pending_treasury(), None);
    let state = fx.escrow.get_escrow_state();
    assert_eq!(state.treasury, treasury);
    assert_eq!(state.pending_treasury, None);
    assert_eq!(state.pending_treasury_effective_at, None);
}

#[test]
fn treasury_getters_do_not_mutate_the_ledger() {
    let env = Env::default();
    env.mock_all_auths();
    let fx = EscrowFixture::new(&env).milestones(&[1_000]).build();
    fx.escrow
        .propose_treasury_update(&fx.admin, &Address::generate(&env));

    let before = env.to_ledger_snapshot();
    fx.escrow.get_treasury();
    fx.escrow.get_pending_treasury();
    assert_eq!(
        crate::all_event_tuples(&env).len(),
        0,
        "treasury getters publish no event"
    );
    fx.escrow.get_treasury();
    fx.escrow.get_pending_treasury();
    assert_eq!(
        before,
        env.to_ledger_snapshot(),
        "treasury getters mutated the ledger"
    );
}

#[test]
fn apply_treasury_update_with_nothing_pending_returns_no_pending_treasury_update() {
    let env = Env::default();
    env.mock_all_auths();
    let fx = EscrowFixture::new(&env).milestones(&[1_000]).build();

    assert_eq!(
        fx.escrow.try_apply_treasury_update(&fx.admin),
        Err(Ok(Error::NoPendingTreasuryUpdate))
    );
}

#[test]
fn apply_treasury_update_before_the_delay_returns_treasury_update_not_ready() {
    let env = Env::default();
    env.mock_all_auths();
    let fx = EscrowFixture::new(&env).milestones(&[1_000]).build();
    fx.escrow
        .propose_treasury_update(&fx.admin, &Address::generate(&env));

    env.ledger()
        .with_mut(|l| l.timestamp += TREASURY_UPDATE_DELAY_SECONDS - 1);
    assert_eq!(
        fx.escrow.try_apply_treasury_update(&fx.admin),
        Err(Ok(Error::TreasuryUpdateNotReady))
    );
    // The proposal survives the early call.
    assert!(fx.escrow.get_pending_treasury().is_some());
}
