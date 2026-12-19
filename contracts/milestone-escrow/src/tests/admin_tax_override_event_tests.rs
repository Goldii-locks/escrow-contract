#![cfg(test)]
//! The `adtxrls` and `adtxrfd` events (issue #1217).

use super::*;
use crate::{all_event_tuples, AdminOverrideTaxRefundEvent, AdminOverrideTaxReleaseEvent, Error};
use soroban_sdk::{symbol_short, Symbol, TryIntoVal};

fn events_named<T: soroban_sdk::TryFromVal<Env, soroban_sdk::Val>>(
    env: &Env,
    name: Symbol,
) -> std::vec::Vec<T>
where
    T::Error: core::fmt::Debug,
{
    all_event_tuples(env)
        .into_iter()
        .filter(|(_, topics, _)| {
            let first: Result<Symbol, _> = topics.get(0).unwrap().try_into_val(env);
            first == Ok(name.clone())
        })
        .map(|(_, _, data)| data.try_into_val(env).unwrap())
        .collect()
}

#[test]
fn tax_release_publishes_adtxrls() {
    let env = Env::default();
    env.mock_all_auths();
    let (_, freelancer, _, admin, token, _, escrow) =
        setup_funded_escrow(&env, vec![&env, 1_000_i128]);
    escrow.set_tax_recipient(&admin, &Address::generate(&env));
    escrow.tax_withholding_deductions(&0u32, &2_500u32);

    escrow.admin_override_tax_release(&admin, &0u32);

    let events: std::vec::Vec<AdminOverrideTaxReleaseEvent> =
        events_named(&env, symbol_short!("adtxrls"));
    assert_eq!(events.len(), 1);
    let e = &events[0];
    assert_eq!(e.admin, admin);
    assert_eq!(e.milestone_index, 0);
    assert_eq!(e.freelancer, freelancer);
    assert_eq!(e.token, token);
    assert_eq!(e.net_amount, 750);
    assert_eq!(e.tax_amount, 250);
    assert_eq!(e.net_amount + e.tax_amount, 1_000);
}

#[test]
fn rejected_tax_release_publishes_no_adtxrls() {
    let env = Env::default();
    env.mock_all_auths();
    let (client_addr, _, _, _, _, _, escrow) = setup_funded_escrow(&env, vec![&env, 1_000_i128]);
    escrow.tax_withholding_deductions(&0u32, &2_500u32);

    assert_eq!(
        escrow.try_admin_override_tax_release(&client_addr, &0u32),
        Err(Ok(Error::Unauthorized))
    );
    let events: std::vec::Vec<AdminOverrideTaxReleaseEvent> =
        events_named(&env, symbol_short!("adtxrls"));
    assert!(events.is_empty());
}

#[test]
fn tax_refund_publishes_adtxrfd_with_gross_amount() {
    let env = Env::default();
    env.mock_all_auths();
    let (client_addr, _, _, admin, token_addr, _, escrow) =
        setup_funded_escrow(&env, vec![&env, 1_000_i128]);
    let recipient = Address::generate(&env);
    escrow.set_tax_recipient(&admin, &recipient);
    escrow.tax_withholding_deductions(&0u32, &2_500u32);
    let token = token::Client::new(&env, &token_addr);
    let client_before = token.balance(&client_addr);
    let recipient_before = token.balance(&recipient);

    escrow.admin_override_tax_refund(&admin, &0u32);

    // Read the events first: later contract calls (balance reads) reset them.
    let events: std::vec::Vec<AdminOverrideTaxRefundEvent> =
        events_named(&env, symbol_short!("adtxrfd"));
    let client_gain = token.balance(&client_addr) - client_before;
    let recipient_gain = token.balance(&recipient) - recipient_before;
    assert_eq!(client_gain, 750);
    assert_eq!(events.len(), 1);
    let e = &events[0];
    assert_eq!(e.admin, admin);
    assert_eq!(e.milestone_index, 0);
    assert_eq!(e.client, client_addr);
    assert_eq!(e.token, token_addr);
    assert_eq!(e.gross_amount, client_gain + recipient_gain);
    assert_eq!(e.gross_amount, 1_000);
}

#[test]
fn tax_refund_without_withholding_record_publishes_no_adtxrfd() {
    let env = Env::default();
    env.mock_all_auths();
    let (_, _, _, admin, _, _, escrow) = setup_funded_escrow(&env, vec![&env, 1_000_i128]);

    assert!(escrow.try_admin_override_tax_refund(&admin, &0u32).is_err());
    let events: std::vec::Vec<AdminOverrideTaxRefundEvent> =
        events_named(&env, symbol_short!("adtxrfd"));
    assert!(events.is_empty());
}
