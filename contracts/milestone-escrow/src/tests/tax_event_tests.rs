#![cfg(test)]
//! The `taxrcpt` and `taxpaid` events (issue #1216).

use super::*;
use crate::{all_event_tuples, Error, TaxPaidEvent, TaxRecipientSetEvent};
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
fn set_tax_recipient_publishes_taxrcpt() {
    let env = Env::default();
    env.mock_all_auths();
    let (_, _, _, admin, _, _, escrow) = setup_funded_escrow(&env, vec![&env, 1_000_i128]);
    let recipient = Address::generate(&env);

    escrow.set_tax_recipient(&admin, &recipient);

    let events: std::vec::Vec<TaxRecipientSetEvent> = events_named(&env, symbol_short!("taxrcpt"));
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].admin, admin);
    assert_eq!(events[0].recipient, recipient);
}

#[test]
fn rejected_set_tax_recipient_publishes_no_taxrcpt() {
    let env = Env::default();
    env.mock_all_auths();
    let (client_addr, _, _, _, _, _, escrow) = setup_funded_escrow(&env, vec![&env, 1_000_i128]);

    assert!(escrow
        .try_set_tax_recipient(&client_addr, &Address::generate(&env))
        .is_err());
    let events: std::vec::Vec<TaxRecipientSetEvent> = events_named(&env, symbol_short!("taxrcpt"));
    assert!(events.is_empty());
}

#[test]
fn tax_settlement_publishes_taxpaid_matching_recipient_balance_change() {
    let env = Env::default();
    env.mock_all_auths();
    let (_, _, _, admin, token_addr, _, escrow) = setup_funded_escrow(&env, vec![&env, 1_000_i128]);
    let recipient = Address::generate(&env);
    escrow.set_tax_recipient(&admin, &recipient);
    escrow.tax_withholding_deductions(&0u32, &2_500u32);
    let token = token::Client::new(&env, &token_addr);
    let before = token.balance(&recipient);

    escrow.admin_override_tax_release(&admin, &0u32);

    let events: std::vec::Vec<TaxPaidEvent> = events_named(&env, symbol_short!("taxpaid"));
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].milestone_index, 0);
    assert_eq!(events[0].recipient, escrow.get_tax_recipient().unwrap());
    assert_eq!(events[0].token, token_addr);
    assert_eq!(events[0].tax_amount, token.balance(&recipient) - before);
    assert_eq!(events[0].tax_amount, 250);
}

#[test]
fn zero_tax_settlement_publishes_no_taxpaid() {
    let env = Env::default();
    env.mock_all_auths();
    let (_, _, _, admin, _, _, escrow) = setup_funded_escrow(&env, vec![&env, 1_000_i128]);
    escrow.set_tax_recipient(&admin, &Address::generate(&env));
    match escrow.try_tax_withholding_deductions(&0u32, &0u32) {
        Ok(_) => {}
        Err(Ok(Error::InvalidRatio)) | Err(Ok(Error::InvalidAmount)) => {
            // A zero rate is rejected outright: nothing can be withheld or paid.
        }
        other => panic!("unexpected result {other:?}"),
    }
    if escrow.try_admin_override_tax_release(&admin, &0u32).is_ok() {
        // settlement ran with a zero tax amount
    }

    let events: std::vec::Vec<TaxPaidEvent> = events_named(&env, symbol_short!("taxpaid"));
    assert!(events.is_empty());
}
