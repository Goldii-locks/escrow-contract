#![cfg(test)]
//! The `pf_charge` event published by `pay_freelancer_with_fee` (issue #1218).

use crate::testutils::{Escrow, EscrowFixture};
use crate::{all_event_tuples, PlatformFeeChargedEvent};
use soroban_sdk::testutils::{Address as _, Ledger};
use soroban_sdk::{symbol_short, Address, Env, Symbol, TryIntoVal};

fn pf_charge_events(env: &Env) -> std::vec::Vec<PlatformFeeChargedEvent> {
    all_event_tuples(env)
        .into_iter()
        .filter(|(_, topics, _)| {
            let first: Result<Symbol, _> = topics.get(0).unwrap().try_into_val(env);
            first == Ok(symbol_short!("pf_charge"))
        })
        .map(|(_, _, data)| data.try_into_val(env).unwrap())
        .collect()
}

fn setup(env: &Env) -> Escrow<'_> {
    env.mock_all_auths();
    EscrowFixture::new(env)
        .milestones(&[10_000])
        .funded()
        .build()
}

fn set_treasury(env: &Env, fx: &Escrow<'_>, treasury: &Address) {
    fx.escrow.propose_treasury_update(&fx.admin, treasury);
    env.ledger()
        .with_mut(|l| l.timestamp += 7 * 24 * 60 * 60 + 1);
    fx.escrow.apply_treasury_update(&fx.admin);
}

#[test]
fn approve_publishes_one_pf_charge_with_fee_details() {
    let env = Env::default();
    let fx = setup(&env);
    let treasury = Address::generate(&env);
    fx.escrow
        .set_platform_fee_allocation(&fx.admin, &0u32, &9_900u32, &100u32);
    set_treasury(&env, &fx, &treasury);
    fx.escrow.mark_delivered(&fx.freelancer, &0);
    let token = fx.token_client();
    let before = token.balance(&fx.freelancer);

    fx.escrow.approve_milestone(&fx.client, &0);

    let events = pf_charge_events(&env);
    assert_eq!(events.len(), 1);
    let e = &events[0];
    assert_eq!(e.recipient, fx.freelancer);
    assert_eq!(e.gross_amount, 10_000);
    assert_eq!(e.fee_amount, 100);
    assert_eq!(e.treasury, treasury);
    assert_eq!(
        e.gross_amount,
        e.fee_amount + (token.balance(&fx.freelancer) - before)
    );
}

#[test]
fn zero_fee_allocation_publishes_no_pf_charge() {
    let env = Env::default();
    let fx = setup(&env);
    fx.escrow
        .set_platform_fee_allocation(&fx.admin, &0u32, &10_000u32, &0u32);
    fx.escrow.mark_delivered(&fx.freelancer, &0);

    fx.escrow.approve_milestone(&fx.client, &0);

    assert!(pf_charge_events(&env).is_empty());
}
