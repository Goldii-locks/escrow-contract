#![cfg(test)]

use soroban_sdk::{
    symbol_short,
    testutils::Address as _,
    Address, Env, IntoVal, Symbol, TryIntoVal,
};

use crate::{
    all_event_tuples,
    tests::admin_set_yield_rate_tests::EscrowFixture,
    Error, YieldRateSetEvent,
};

fn yldrate_events(env: &Env) -> soroban_sdk::Vec<(soroban_sdk::Vec<Symbol>, soroban_sdk::Val)> {
    let mut matching = soroban_sdk::Vec::new(env);
    let expected = symbol_short!("yldrate");
    for (topics, data) in all_event_tuples(env).iter() {
        if let Some(first) = topics.get(0) {
            if first == expected {
                matching.push_back((topics.clone(), data.clone()));
            }
        }
    }
    matching
}

#[test]
fn admin_set_yield_rate_publishes_yldrate_event_with_old_and_new_rates() {
    let env = Env::default();
    let fixture = EscrowFixture::new(&env).funded().build();
    let admin = fixture.admin.clone();

    fixture.contract.admin_set_yield_rate(&admin, &100);
    let first_events = yldrate_events(&env);
    assert_eq!(first_events.len(), 1);
    let (first_topics, first_data) = first_events.get(0).unwrap();
    assert_eq!(first_topics.get(0).unwrap(), symbol_short!("yldrate"));
    let first_payload: YieldRateSetEvent = first_data.try_into_val(&env).unwrap();
    assert_eq!(first_payload.admin, admin);
    assert_eq!(first_payload.old_rate_bps, 0);
    assert_eq!(first_payload.new_rate_bps, 100);

    fixture.contract.admin_set_yield_rate(&admin, &250);
    let events = yldrate_events(&env);
    assert_eq!(events.len(), 2);
    let (topics, data) = events.get(1).unwrap();
    assert_eq!(topics.get(0).unwrap(), symbol_short!("yldrate"));
    let payload: YieldRateSetEvent = data.try_into_val(&env).unwrap();
    assert_eq!(payload.admin, admin);
    assert_eq!(payload.old_rate_bps, 100);
    assert_eq!(payload.new_rate_bps, 250);
}

#[test]
fn rejected_admin_set_yield_rate_publishes_no_yldrate_event() {
    let env = Env::default();
    let fixture = EscrowFixture::new(&env).funded().build();
    let attacker = Address::generate(&env);

    let result = fixture.contract.try_admin_set_yield_rate(&attacker, &250);
    assert_eq!(result, Err(Ok(Error::Unauthorized)));

    assert_eq!(yldrate_events(&env).len(), 0);
}