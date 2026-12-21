#![cfg(test)]
//! Event coverage for `remove_whitelisted_token` (issue #1212).
//!
//! Indexers and the backend read the `wldel` event whose payload is
//! `TokenRemovedEvent`. These tests pin the topic, the exact event count and
//! every payload field so a dropped event or a renamed topic cannot pass CI.
//!
//! Note: the host keeps events for the most recent top-level invocation only.
//! Each test therefore reads the events immediately after the call under test
//! and before any other contract call.

use super::*;
use crate::{Error, TokenRemovedEvent};
use soroban_sdk::{symbol_short, vec, Address, Env, Symbol, TryIntoVal, Val};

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

/// Removing a whitelisted token publishes exactly one `wldel` event with the
/// admin and the removed token in its payload.
#[test]
fn wldel_remove_publishes_exactly_one_event_with_full_payload() {
    let env = Env::default();
    env.mock_all_auths();

    let (admin_addr, _, _, _, first_token, _, escrow) = setup_multisig_env(&env);
    let second_token = env
        .register_stellar_asset_contract_v2(admin_addr.clone())
        .address();
    escrow.add_whitelisted_token(&admin_addr, &second_token);
    assert_eq!(
        escrow.get_whitelisted_tokens(),
        vec![&env, first_token.clone(), second_token.clone()]
    );

    escrow.remove_whitelisted_token(&admin_addr, &first_token);

    // Read events before any other contract call clears the event buffer.
    let events = events_with_topic(&env, symbol_short!("wldel"));
    assert_eq!(
        events.len(),
        1,
        "remove_whitelisted_token must publish exactly one wldel event"
    );

    let (_, topics, data) = events.last().expect("wldel event was emitted");
    assert_eq!(topics.len(), 1, "wldel must carry a single topic");
    let topic: Symbol = topics.get(0).unwrap().try_into_val(&env).unwrap();
    assert_eq!(topic, symbol_short!("wldel"));

    let payload: TokenRemovedEvent = data.try_into_val(&env).unwrap();
    assert_eq!(
        payload,
        TokenRemovedEvent {
            admin: admin_addr.clone(),
            token: first_token.clone(),
        }
    );
    assert_eq!(payload.admin, admin_addr);
    assert_eq!(payload.token, first_token);

    // The other token remains whitelisted.
    assert_eq!(escrow.get_whitelisted_tokens(), vec![&env, second_token]);
}

/// Removing a token that is not whitelisted is rejected with
/// `TokenNotWhitelisted` and publishes no `wldel` event.
#[test]
fn wldel_rejected_call_for_unknown_token_publishes_no_event() {
    let env = Env::default();
    env.mock_all_auths();

    let (admin_addr, _, _, _, first_token, _, escrow) = setup_multisig_env(&env);
    let second_token = env
        .register_stellar_asset_contract_v2(admin_addr.clone())
        .address();
    escrow.add_whitelisted_token(&admin_addr, &second_token);
    let unknown_token = env
        .register_stellar_asset_contract_v2(admin_addr.clone())
        .address();

    assert_eq!(
        escrow.try_remove_whitelisted_token(&admin_addr, &unknown_token),
        Err(Ok(Error::TokenNotWhitelisted))
    );
    assert!(
        events_with_topic(&env, symbol_short!("wldel")).is_empty(),
        "rejected call must not publish wldel"
    );

    let whitelist_after = escrow.get_whitelisted_tokens();
    assert_eq!(
        whitelist_after,
        vec![&env, first_token, second_token],
        "rejected call must leave the whitelist unchanged"
    );
}
