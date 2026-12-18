use soroban_sdk::{
    symbol_short,
    testutils::{Address as _, Events},
    vec, Address, Env, IntoVal, Symbol, TryIntoVal,
};

use crate::{
    errors::Error,
    events::{AdminOverrideTaxRefundEvent, AdminOverrideTaxReleaseEvent},
    tests::setup::{create_funded_milestone, setup_contract},
};

fn last_event_topics(env: &Env) -> Option<soroban_sdk::Vec<soroban_sdk::Val>> {
    let events = crate::all_event_tuples(env);
    events.last().map(|(_, topics, _)| topics)
}

fn find_event_by_topic(
    env: &Env,
    topic: Symbol,
) -> Option<(soroban_sdk::Vec<soroban_sdk::Val>, soroban_sdk::Val)> {
    let events = crate::all_event_tuples(env);
    let mut found = None;
    for (_, topics, data) in events.iter() {
        if let Some(first) = topics.get(0) {
            let sym: Result<Symbol, _> = first.try_into_val(env);
            if let Ok(s) = sym {
                if s == topic {
                    found = Some((topics, data));
                }
            }
        }
    }
    found
}

fn count_events_by_topic(env: &Env, topic: Symbol) -> u32 {
    let events = crate::all_event_tuples(env);
    let mut count = 0u32;
    for (_, topics, _) in events.iter() {
        if let Some(first) = topics.get(0) {
            let sym: Result<Symbol, _> = first.try_into_val(env);
            if let Ok(s) = sym {
                if s == topic {
                    count += 1;
                }
            }
        }
    }
    count
}

#[test]
fn admin_override_tax_release_publishes_adtxrls_event() {
    let env = Env::default();
    env.mock_all_auths();

    let (client, freelancer, admin, token, contract_id) = setup_contract(&env);
    create_funded_milestone(&env, &contract_id, &client, &freelancer, &token, 1_000);

    let contract = crate::MilestoneEscrowClient::new(&env, &contract_id);
    contract.tax_withholding_deductions(&0, &2_500);

    contract.admin_override_tax_release(&admin, &0);

    let topic = symbol_short!("adtxrls");
    assert_eq!(count_events_by_topic(&env, topic), 1);

    let (topics, data) = find_event_by_topic(&env, topic).expect("adtxrls event not published");
    let first: Symbol = topics.get(0).unwrap().try_into_val(&env).unwrap();
    assert_eq!(first, topic);

    let payload: AdminOverrideTaxReleaseEvent = data.try_into_val(&env).unwrap();
    assert_eq!(payload.admin, admin);
    assert_eq!(payload.milestone_index, 0);
    assert_eq!(payload.freelancer, freelancer);
    assert_eq!(payload.token, token);
    assert_eq!(payload.net_amount, 750);
    assert_eq!(payload.tax_amount, 250);
    assert_eq!(payload.net_amount + payload.tax_amount, 1_000);
}

#[test]
fn admin_override_tax_release_rejected_publishes_no_adtxrls_event() {
    let env = Env::default();
    env.mock_all_auths();

    let (client, freelancer, _admin, token, contract_id) = setup_contract(&env);
    create_funded_milestone(&env, &contract_id, &client, &freelancer, &token, 1_000);

    let contract = crate::MilestoneEscrowClient::new(&env, &contract_id);
    contract.tax_withholding_deductions(&0, &2_500);

    let non_admin = Address::generate(&env);
    let result = contract.try_admin_override_tax_release(&non_admin, &0);
    assert_eq!(result, Err(Ok(Error::Unauthorized)));

    let topic = symbol_short!("adtxrls");
    assert_eq!(count_events_by_topic(&env, topic), 0);
}

#[test]
fn admin_override_tax_refund_publishes_adtxrfd_event() {
    let env = Env::default();
    env.mock_all_auths();

    let (client, freelancer, admin, token, contract_id) = setup_contract(&env);
    create_funded_milestone(&env, &contract_id, &client, &freelancer, &token, 1_000);

    let contract = crate::MilestoneEscrowClient::new(&env, &contract_id);
    contract.tax_withholding_deductions(&0, &2_500);

    let token_client = soroban_sdk::token::Client::new(&env, &token);
    let client_before = token_client.balance(&client);
    let recipient_before = token_client.balance(&admin);

    contract.admin_override_tax_refund(&admin, &0);

    let client_after = token_client.balance(&client);
    let recipient_after = token_client.balance(&admin);

    let client_delta = client_after - client_before;
    let recipient_delta = recipient_after - recipient_before;

    assert_eq!(client_delta, 750);
    assert_eq!(recipient_delta, 250);

    let topic = symbol_short!("adtxrfd");
    assert_eq!(count_events_by_topic(&env, topic), 1);

    let (topics, data) = find_event_by_topic(&env, topic).expect("adtxrfd event not published");
    let first: Symbol = topics.get(0).unwrap().try_into_val(&env).unwrap();
    assert_eq!(first, topic);

    let payload: AdminOverrideTaxRefundEvent = data.try_into_val(&env).unwrap();
    assert_eq!(payload.admin, admin);
    assert_eq!(payload.milestone_index, 0);
    assert_eq!(payload.client, client);
    assert_eq!(payload.token, token);
    assert_eq!(payload.gross_amount, 1_000);
    assert_eq!(payload.gross_amount, client_delta + recipient_delta);
}

#[test]
fn admin_override_tax_refund_without_withholding_publishes_no_adtxrfd_event() {
    let env = Env::default();
    env.mock_all_auths();

    let (client, freelancer, admin, token, contract_id) = setup_contract(&env);
    create_funded_milestone(&env, &contract_id, &client, &freelancer, &token, 1_000);

    let contract = crate::MilestoneEscrowClient::new(&env, &contract_id);

    let result = contract.try_admin_override_tax_refund(&admin, &0);
    assert_eq!(result, Err(Ok(Error::InvalidStatus)));

    let topic = symbol_short!("adtxrfd");
    assert_eq!(count_events_by_topic(&env, topic), 0);
}