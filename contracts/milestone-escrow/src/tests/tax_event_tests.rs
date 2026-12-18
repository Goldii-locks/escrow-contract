#![cfg(test)]

use soroban_sdk::{
    symbol_short,
    testutils::{Address as _, Events},
    Address, Env, IntoVal, Symbol, TryIntoVal,
};

use crate::{
    all_event_tuples, Error, TaxPaidEvent, TaxRecipientSetEvent,
};

use super::{
    setup_contract, setup_funded_milestone, setup_token, setup_users,
};

#[test]
fn test_set_tax_recipient_publishes_taxrcpt_event() {
    let env = Env::default();
    env.mock_all_auths();

    let (contract_id, client) = setup_contract(&env);
    let (admin, _freelancer, _client_user) = setup_users(&env);
    let recipient = Address::generate(&env);

    let before = all_event_tuples(&env).len();

    client.set_tax_recipient(&admin, &recipient);

    let events = all_event_tuples(&env);
    assert_eq!(events.len(), before + 1, "expected exactly one event");

    let (topics, data) = events.last().unwrap().clone();
    assert_eq!(topics.len(), 1);
    let topic: Symbol = topics.get(0).unwrap().try_into_val(&env).unwrap();
    assert_eq!(topic, symbol_short!("taxrcpt"));

    let payload: TaxRecipientSetEvent = data.try_into_val(&env).unwrap();
    assert_eq!(payload.admin, admin);
    assert_eq!(payload.recipient, recipient);

    // Sanity: the stored recipient matches the event payload.
    assert_eq!(client.get_tax_recipient(), recipient);
}

#[test]
fn test_rejected_set_tax_recipient_publishes_no_taxrcpt_event() {
    let env = Env::default();
    env.mock_all_auths();

    let (_contract_id, client) = setup_contract(&env);
    let (_admin, _freelancer, client_user) = setup_users(&env);
    let recipient = Address::generate(&env);

    let before = all_event_tuples(&env).len();

    let result = client.try_set_tax_recipient(&client_user, &recipient);
    assert_eq!(result, Err(Ok(Error::Unauthorized)));

    let events = all_event_tuples(&env);
    assert_eq!(events.len(), before, "rejected call must not publish events");
    for (topics, _data) in events.iter() {
        if let Some(topic_val) = topics.get(0) {
            if let Ok(topic) = topic_val.try_into_val::<Symbol>(&env) {
                assert_ne!(topic, symbol_short!("taxrcpt"));
            }
        }
    }
}

#[test]
fn test_admin_override_tax_release_publishes_taxpaid_event() {
    let env = Env::default();
    env.mock_all_auths();

    let (contract_id, client) = setup_contract(&env);
    let (admin, _freelancer, _client_user) = setup_users(&env);
    let (token_id, token_client) = setup_token(&env);

    let milestone_index: u32 = 0;
    setup_funded_milestone(&env, &contract_id, &client, &token_id, milestone_index);

    let recipient = Address::generate(&env);
    client.set_tax_recipient(&admin, &recipient);
    assert_eq!(client.get_tax_recipient(), recipient);

    // 2_500 bps = 25% withholding.
    client.tax_withholding_deductions(&milestone_index, &2_500u32);

    let recipient_balance_before = token_client.balance(&recipient);
    let before = all_event_tuples(&env).len();

    client.admin_override_tax_release(&admin, &milestone_index);

    let events = all_event_tuples(&env);
    let taxpaid_events: Vec<(soroban_sdk::Vec<soroban_sdk::Val>, soroban_sdk::Val)> = events
        .iter()
        .skip(before)
        .filter(|(topics, _)| {
            topics
                .get(0)
                .and_then(|v| v.try_into_val::<Symbol>(&env).ok())
                .map(|s| s == symbol_short!("taxpaid"))
                .unwrap_or(false)
        })
        .cloned()
        .collect();

    assert_eq!(taxpaid_events.len(), 1, "expected exactly one taxpaid event");

    let (topics, data) = taxpaid_events[0].clone();
    assert_eq!(topics.len(), 1);
    let topic: Symbol = topics.get(0).unwrap().try_into_val(&env).unwrap();
    assert_eq!(topic, symbol_short!("taxpaid"));

    let payload: TaxPaidEvent = data.try_into_val(&env).unwrap();
    assert_eq!(payload.milestone_index, milestone_index);
    assert_eq!(payload.recipient, client.get_tax_recipient());
    assert_eq!(payload.token, token_id);

    let recipient_balance_after = token_client.balance(&recipient);
    let balance_change = recipient_balance_after - recipient_balance_before;
    assert!(balance_change > 0, "expected non-zero tax payout");
    assert_eq!(payload.tax_amount, balance_change);
}

#[test]
fn test_zero_tax_settlement_publishes_no_taxpaid_event() {
    let env = Env::default();
    env.mock_all_auths();

    let (contract_id, client) = setup_contract(&env);
    let (admin, _freelancer, _client_user) = setup_users(&env);
    let (token_id, _token_client) = setup_token(&env);

    let milestone_index: u32 = 0;
    setup_funded_milestone(&env, &contract_id, &client, &token_id, milestone_index);

    let recipient = Address::generate(&env);
    client.set_tax_recipient(&admin, &recipient);

    // 0 bps => zero tax amount.
    client.tax_withholding_deductions(&milestone_index, &0u32);

    let before = all_event_tuples(&env).len();

    client.admin_override_tax_release(&admin, &milestone_index);

    let events = all_event_tuples(&env);
    for (topics, _data) in events.iter().skip(before) {
        if let Some(topic_val) = topics.get(0) {
            if let Ok(topic) = topic_val.try_into_val::<Symbol>(&env) {
                assert_ne!(
                    topic,
                    symbol_short!("taxpaid"),
                    "zero tax amount must not publish taxpaid"
                );
            }
        }
    }
}