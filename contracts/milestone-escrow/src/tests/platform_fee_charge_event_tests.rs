#![cfg(test)]

use crate::tests::treasury_fee_tests::*;
use crate::*;
use soroban_sdk::testutils::Ledger;
use soroban_sdk::{symbol_short, try_into_val, vec, Env, IntoVal, Symbol};

#[test]
fn test_pf_charge_event_published_with_treasury_fee() {
    let env = Env::default();
    env.mock_all_auths();

    let (client, admin, freelancer, _client_addr, _treasury) = setup_treasury_fee_env(&env);

    // Configure a treasury fee allocation: 0 / 9_900 / 100 (1% fee)
    client.set_platform_fee_allocation(&admin, &0, &9_900, &100);

    // Propose and apply a treasury update
    let new_treasury = Address::generate(&env);
    let delay = 100u64;
    client.propose_treasury_update(&admin, &new_treasury, &delay);

    env.ledger().with_mut(|li| {
        li.timestamp += delay + 1;
    });

    client.apply_treasury_update(&admin);

    // Create and approve a milestone
    let milestone_id = create_milestone_for_fee_test(&env, &client, &admin, &freelancer, 10_000);

    let balance_before = client.get_freelancer_balance(&freelancer);

    client.approve_milestone(&admin, &milestone_id);

    let balance_after = client.get_freelancer_balance(&freelancer);
    let balance_change = balance_after - balance_before;

    // Find the pf_charge event
    let events = crate::all_event_tuples(&env);
    let mut pf_charge_events = vec![&env];
    for (contract, topics, data) in events.iter() {
        if contract == client.address && topics.len() > 0 {
            let topic0: Symbol = topics.get(0).unwrap().into_val(&env);
            if topic0 == symbol_short!("pf_charge") {
                pf_charge_events.push_back((topics, data));
            }
        }
    }

    assert_eq!(pf_charge_events.len(), 1, "expected exactly one pf_charge event");

    let (topics, data) = pf_charge_events.get(0).unwrap();
    let topic0: Symbol = topics.get(0).unwrap().into_val(&env);
    assert_eq!(topic0, symbol_short!("pf_charge"));

    let payload: PlatformFeeChargedEvent = data.try_into_val(&env).unwrap();

    assert_eq!(payload.recipient, freelancer);
    assert_eq!(payload.treasury, new_treasury);
    assert_eq!(payload.fee_amount, 100);
    assert_eq!(payload.gross_amount, 10_000);
    assert_eq!(payload.gross_amount, payload.fee_amount + balance_change);
}

#[test]
fn test_no_pf_charge_event_with_zero_treasury_fee() {
    let env = Env::default();
    env.mock_all_auths();

    let (client, admin, freelancer, _client_addr, _treasury) = setup_treasury_fee_env(&env);

    // Configure a zero treasury fee allocation: 0 / 10_000 / 0
    client.set_platform_fee_allocation(&admin, &0, &10_000, &0);

    let milestone_id = create_milestone_for_fee_test(&env, &client, &admin, &freelancer, 10_000);

    client.approve_milestone(&admin, &milestone_id);

    let events = crate::all_event_tuples(&env);
    for (contract, topics, _data) in events.iter() {
        if contract == client.address && topics.len() > 0 {
            let topic0: Symbol = topics.get(0).unwrap().into_val(&env);
            assert_ne!(
                topic0,
                symbol_short!("pf_charge"),
                "pf_charge event must not be published when treasury fee is zero"
            );
        }
    }
}