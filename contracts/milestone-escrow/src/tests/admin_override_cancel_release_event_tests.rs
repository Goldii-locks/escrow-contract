#![cfg(test)]
//! Event coverage for `admin_override_cancel_release` (issue #1213).
//!
//! Indexers and the backend read the `adcovls` event whose payload is
//! `AdminCancelOverrideReleaseEvent`. These tests pin the topic, the exact
//! event count and every payload field so a dropped event or a renamed topic
//! cannot pass CI.
//!
//! Note: the host keeps events for the most recent top-level invocation only.
//! Each test therefore reads the events immediately after the call under test
//! and before any other contract call (such as a balance read).

use super::*;
use crate::{AdminCancelOverrideReleaseEvent, Error};
use soroban_sdk::{symbol_short, token, vec, Address, Env, Symbol, TryIntoVal, Val};

/// All emitted events whose first topic is `topic`.
fn events_with_topic(
    env: &Env,
    topic: Symbol,
) -> std::vec::Vec<(Address, soroban_sdk::Vec<Val>, Val)> {
    crate::all_event_tuples(env)
        .into_iter()
        .filter(|(_, topics, _)| {
            let first: Option<Symbol> = topics.get(0).and_then(|t| t.try_into_val(env).ok());
            first.as_ref() == Some(&topic)
        })
        .collect()
}

/// A successful `admin_override_cancel_release` publishes exactly one
/// `adcovls` event whose payload matches the admin, the freelancer, the token
/// and the amount actually paid to the freelancer.
#[test]
fn adcovls_release_publishes_exactly_one_event_with_full_payload() {
    let env = Env::default();
    env.mock_all_auths();

    let (client_addr, freelancer_addr, _, admin_addr, token_id, _, escrow) =
        setup_funded_escrow(&env, vec![&env, 3_000_i128, 7_000_i128]);

    escrow.cancel_escrow(&client_addr);
    escrow.cancel_escrow(&freelancer_addr);

    let token = token::Client::new(&env, &token_id);
    let freelancer_before = token.balance(&freelancer_addr);

    escrow.admin_override_cancel_release(&admin_addr);

    // Read events before any other contract call clears the event buffer.
    let events = events_with_topic(&env, symbol_short!("adcovls"));
    assert_eq!(
        events.len(),
        1,
        "admin_override_cancel_release must publish exactly one adcovls event"
    );

    let (_, topics, data) = events.last().expect("adcovls event was emitted");
    assert_eq!(topics.len(), 1, "adcovls must carry a single topic");
    let topic: Symbol = topics.get(0).unwrap().try_into_val(&env).unwrap();
    assert_eq!(topic, symbol_short!("adcovls"));

    let payload: AdminCancelOverrideReleaseEvent = data.try_into_val(&env).unwrap();
    let freelancer_after = token.balance(&freelancer_addr);
    let released = freelancer_after - freelancer_before;

    assert_eq!(
        payload,
        AdminCancelOverrideReleaseEvent {
            admin: admin_addr.clone(),
            freelancer: freelancer_addr.clone(),
            token: token_id.clone(),
            total_released: released,
        }
    );
    assert_eq!(payload.admin, admin_addr);
    assert_eq!(payload.freelancer, freelancer_addr);
    assert_eq!(payload.token, token_id);
    assert_eq!(payload.total_released, 10_000);
}

/// A call before the cancel lock exists is rejected with `InvalidStatus` and
/// publishes no `adcovls` event.
#[test]
fn adcovls_call_before_cancel_lock_publishes_no_event() {
    let env = Env::default();
    env.mock_all_auths();

    let (_, _, _, admin_addr, _, _, escrow) =
        setup_funded_escrow(&env, vec![&env, 1_000_i128]);

    assert_eq!(
        escrow.try_admin_override_cancel_release(&admin_addr),
        Err(Ok(Error::InvalidStatus))
    );
    assert!(
        events_with_topic(&env, symbol_short!("adcovls")).is_empty(),
        "rejected call must not publish adcovls"
    );
}

/// An unauthorized caller on a cancel-locked escrow is rejected with
/// `Unauthorized` and publishes no `adcovls` event.
#[test]
fn adcovls_unauthorized_call_publishes_no_event() {
    let env = Env::default();
    env.mock_all_auths();

    let (client_addr, freelancer_addr, _, _, _, _, escrow) =
        setup_funded_escrow(&env, vec![&env, 1_000_i128]);
    escrow.cancel_escrow(&client_addr);
    escrow.cancel_escrow(&freelancer_addr);

    let attacker = Address::generate(&env);
    assert_eq!(
        escrow.try_admin_override_cancel_release(&attacker),
        Err(Ok(Error::Unauthorized))
    );
    assert!(
        events_with_topic(&env, symbol_short!("adcovls")).is_empty(),
        "rejected call must not publish adcovls"
    );
}
