#![cfg(test)]
//! The `yldrate` event published by `admin_set_yield_rate` (issue #1215).

use crate::testutils::{Escrow, EscrowFixture};
use crate::{all_event_tuples, Error, YieldRateSetEvent};
use soroban_sdk::{testutils::Address as _, Address, Env, Symbol, TryIntoVal};

fn setup(env: &Env) -> Escrow<'_> {
    env.mock_all_auths();
    EscrowFixture::new(env).funded().build()
}

fn yldrate_events(env: &Env) -> std::vec::Vec<YieldRateSetEvent> {
    all_event_tuples(env)
        .into_iter()
        .filter(|(_, topics, _)| {
            let first: Result<Symbol, _> = topics.get(0).unwrap().try_into_val(env);
            first == Ok(Symbol::new(env, "yldrate"))
        })
        .map(|(_, _, data)| data.try_into_val(env).unwrap())
        .collect()
}

#[test]
fn publishes_one_event_with_old_and_new_rate() {
    let env = Env::default();
    let fx = setup(&env);

    fx.escrow.admin_set_yield_rate(&fx.admin, &100u32);
    let first = yldrate_events(&env);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].admin, fx.admin);
    assert_eq!(first[0].old_rate_bps, 0);
    assert_eq!(first[0].new_rate_bps, 100);

    fx.escrow.admin_set_yield_rate(&fx.admin, &250u32);
    let second = yldrate_events(&env);
    let last = second.last().expect("yldrate event");
    assert_eq!(last.admin, fx.admin);
    assert_eq!(last.old_rate_bps, 100);
    assert_eq!(last.new_rate_bps, 250);
}

#[test]
fn rejected_call_publishes_no_event() {
    let env = Env::default();
    let fx = setup(&env);
    let attacker = Address::generate(&env);

    assert_eq!(
        fx.escrow.try_admin_set_yield_rate(&attacker, &500u32),
        Err(Ok(Error::Unauthorized))
    );
    assert!(yldrate_events(&env).is_empty());
}
