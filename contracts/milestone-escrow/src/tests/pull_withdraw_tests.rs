#![cfg(test)]
//! Tests for the pull-based fallback behind every settlement payout.
//!
//! A SAC-wrapped classic asset rejects a transfer to an account whose
//! trustline is missing or deauthorized. Settlement must not revert in that
//! case: the payout is credited to the recipient and claimed later through
//! `withdraw`, which only succeeds once the account can receive again.

use crate::test::{decision_hash, dispute_reason_hash};
use crate::{
    CreditedEvent, DataKey, Error, MilestoneEscrow, MilestoneEscrowClient, WithdrawnEvent,
    TTL_EXTEND_TO, TTL_THRESHOLD,
};
use soroban_sdk::testutils::{storage::Persistent as _, Address as _, IssuerFlags, Ledger};
use soroban_sdk::{symbol_short, token, vec, Address, Env, Symbol, TryIntoVal};

pub(super) fn setup_revocable_escrow(
    env: &Env,
) -> (
    Address,
    Address,
    token::StellarAssetClient<'_>,
    token::Client<'_>,
    MilestoneEscrowClient<'_>,
    Address,
) {
    let client_addr = Address::generate(env);
    let freelancer_addr = Address::generate(env);
    let arbiter_addr = Address::generate(env);
    let admin_addr = Address::generate(env);

    let sac = env.register_stellar_asset_contract_v2(admin_addr.clone());
    // Deauthorizing a holder requires the issuer to be auth-revocable.
    sac.issuer().set_flag(IssuerFlags::RevocableFlag);
    let token_id = sac.address();
    let token_admin = token::StellarAssetClient::new(env, &token_id);
    let token_client = token::Client::new(env, &token_id);
    token_admin.mint(&client_addr, &1_000);

    let contract_id = env.register(MilestoneEscrow, ());
    let client = MilestoneEscrowClient::new(env, &contract_id);
    client.initialize(
        &admin_addr,
        &client_addr,
        &freelancer_addr,
        &arbiter_addr,
        &token_id,
        &604800,
        &vec![env, 1_000_i128],
        &crate::spec_hashes_for(&vec![env, 1_000_i128]),
    );
    client.accept_job(&freelancer_addr);
    client.accept_arbiter(&arbiter_addr);
    client.fund(&client_addr);

    (
        client_addr,
        freelancer_addr,
        token_admin,
        token_client,
        client,
        contract_id,
    )
}

fn credited_events(env: &Env) -> std::vec::Vec<(Address, CreditedEvent)> {
    crate::all_event_tuples(env)
        .iter()
        .filter_map(|(_, topics, data)| {
            let name: Symbol = topics.get(0)?.try_into_val(env).ok()?;
            if name != symbol_short!("credited") {
                return None;
            }
            let recipient: Address = topics.get(1)?.try_into_val(env).ok()?;
            let event: CreditedEvent = data.try_into_val(env).ok()?;
            Some((recipient, event))
        })
        .collect()
}

#[test]
fn test_approve_succeeds_without_trustline_and_withdraw_waits_for_it() {
    let env = Env::default();
    env.mock_all_auths();

    let (client_addr, freelancer_addr, token_admin, token_client, client, contract_id) =
        setup_revocable_escrow(&env);

    client.mark_delivered(&freelancer_addr, &0u32);

    // The freelancer can no longer receive the asset.
    token_admin.set_authorized(&freelancer_addr, &false);

    // Settlement is not blocked by the recipient's account state.
    client.approve_milestone(&client_addr, &0u32);
    assert_eq!(token_client.balance(&freelancer_addr), 0);
    assert_eq!(token_client.balance(&contract_id), 1_000);

    // Withdrawing fails while the recipient still cannot receive...
    assert!(client.try_withdraw(&freelancer_addr).is_err());
    assert_eq!(token_client.balance(&contract_id), 1_000);

    // ...and succeeds once it can.
    token_admin.set_authorized(&freelancer_addr, &true);
    client.withdraw(&freelancer_addr);
    assert_eq!(token_client.balance(&freelancer_addr), 1_000);
    assert_eq!(token_client.balance(&contract_id), 0);

    // The credit is consumed exactly once.
    assert_eq!(
        client.try_withdraw(&freelancer_addr),
        Err(Ok(Error::InvalidAmount))
    );
}

#[test]
fn test_refund_without_trustline_is_credited_to_client() {
    let env = Env::default();
    env.mock_all_auths();

    let (client_addr, freelancer_addr, token_admin, token_client, client, contract_id) =
        setup_revocable_escrow(&env);
    let arbiter_addr = client.get_job().arbiter;

    // Disputes need delivered work (#784).
    client.mark_delivered(&freelancer_addr, &0u32);
    client.raise_dispute(&client_addr, &0u32, &dispute_reason_hash(&env));
    token_admin.set_authorized(&client_addr, &false);

    client.resolve_dispute(&arbiter_addr, &0u32, &false, &decision_hash(&env));
    assert_eq!(token_client.balance(&client_addr), 0);

    token_admin.set_authorized(&client_addr, &true);
    client.withdraw(&client_addr);
    assert_eq!(token_client.balance(&client_addr), 1_000);
    assert_eq!(token_client.balance(&contract_id), 0);
}

#[test]
fn test_payout_with_trustline_is_pushed_directly() {
    let env = Env::default();
    env.mock_all_auths();

    let (client_addr, freelancer_addr, _token_admin, token_client, client, contract_id) =
        setup_revocable_escrow(&env);

    client.mark_delivered(&freelancer_addr, &0u32);
    client.approve_milestone(&client_addr, &0u32);

    // Nothing is credited when the push succeeds.
    assert_eq!(token_client.balance(&freelancer_addr), 1_000);
    assert_eq!(token_client.balance(&contract_id), 0);
    assert!(credited_events(&env).is_empty());
    assert_eq!(
        client.try_withdraw(&freelancer_addr),
        Err(Ok(Error::InvalidAmount))
    );
}

#[test]
fn test_credited_event_is_indexed_and_reports_the_new_owed_total() {
    let env = Env::default();
    env.mock_all_auths();

    let (client_addr, freelancer_addr, token_admin, _, client, _) = setup_revocable_escrow(&env);

    client.mark_delivered(&freelancer_addr, &0u32);
    token_admin.set_authorized(&freelancer_addr, &false);
    client.approve_milestone(&client_addr, &0u32);

    assert_eq!(
        credited_events(&env),
        std::vec![(
            freelancer_addr,
            CreditedEvent {
                amount: 1_000,
                total_owed: 1_000,
            },
        )]
    );
}

#[test]
fn test_owed_credit_ttl_survives_idle_period_and_withdraw_succeeds() {
    let env = Env::default();
    env.mock_all_auths();

    let (client_addr, freelancer_addr, token_admin, token_client, client, contract_id) =
        setup_revocable_escrow(&env);
    client.mark_delivered(&freelancer_addr, &0u32);
    token_admin.set_authorized(&freelancer_addr, &false);
    client.approve_milestone(&client_addr, &0u32);

    let owed_key = DataKey::Owed(freelancer_addr.clone());
    let live_until = env.as_contract(&contract_id, || {
        env.storage().persistent().get_ttl(&owed_key)
    });
    assert!(
        live_until >= TTL_EXTEND_TO,
        "owed credit TTL should be extended when it is written"
    );

    let sequence = env.ledger().sequence();
    env.ledger()
        .set_sequence_number(sequence + TTL_THRESHOLD + 1);
    assert!(
        env.as_contract(&contract_id, || {
            env.storage().persistent().has(&owed_key)
        }),
        "owed credit should remain available after the default TTL threshold"
    );

    token_admin.set_authorized(&freelancer_addr, &true);
    client.withdraw(&freelancer_addr);
    assert_eq!(token_client.balance(&freelancer_addr), 1_000);
}

/// A credited refund stays owed to the client, so `sweep_excess` must not
/// treat it as surplus (#755, #760).
#[test]
fn test_sweep_excess_does_not_take_credited_balances() {
    let env = Env::default();
    env.mock_all_auths();

    let (client_addr, freelancer_addr, token_admin, token_client, client, contract_id) =
        setup_revocable_escrow(&env);
    let arbiter_addr = client.get_job().arbiter;

    client.mark_delivered(&freelancer_addr, &0u32);
    client.raise_dispute(&client_addr, &0u32, &dispute_reason_hash(&env));
    token_admin.set_authorized(&client_addr, &false);
    client.resolve_dispute(&arbiter_addr, &0u32, &false, &decision_hash(&env));
    token_admin.set_authorized(&client_addr, &true);

    // Everything left in the contract is the client's credited refund.
    assert_eq!(token_client.balance(&contract_id), 1_000);
    assert_eq!(
        client.try_sweep_excess(&client_addr, &token_client.address),
        Err(Ok(Error::NothingToSweep))
    );

    // A genuine surplus on top of the credit is still recoverable.
    token_admin.mint(&contract_id, &50);
    assert_eq!(client.sweep_excess(&client_addr, &token_client.address), 50);
    assert_eq!(token_client.balance(&contract_id), 1_000);
}

/// A recipient that can never receive at its own address sends the credit to
/// a working one with `withdraw_to` (#1012).
#[test]
fn test_withdraw_to_pays_owed_credit_to_another_address() {
    let env = Env::default();
    env.mock_all_auths();

    let (client_addr, freelancer_addr, token_admin, token_client, client, contract_id) =
        setup_revocable_escrow(&env);
    let new_addr = Address::generate(&env);

    client.mark_delivered(&freelancer_addr, &0u32);
    token_admin.set_authorized(&freelancer_addr, &false);
    client.approve_milestone(&client_addr, &0u32);
    assert_eq!(token_client.balance(&freelancer_addr), 0);

    // The freelancer stays deauthorized; the credit goes to another address.
    client.withdraw_to(&freelancer_addr, &new_addr);
    assert_eq!(token_client.balance(&new_addr), 1_000);
    assert_eq!(token_client.balance(&freelancer_addr), 0);
    assert_eq!(token_client.balance(&contract_id), 0);

    env.as_contract(&contract_id, || {
        assert!(!env
            .storage()
            .persistent()
            .has(&DataKey::Owed(freelancer_addr.clone())));
        assert_eq!(
            env.storage()
                .instance()
                .get::<_, i128>(&DataKey::TotalOwed)
                .unwrap_or(0),
            0
        );
    });

    assert_eq!(
        client.try_withdraw_to(&freelancer_addr, &new_addr),
        Err(Ok(Error::InvalidAmount))
    );
}

#[test]
fn test_withdraw_to_rejects_contract_as_recipient() {
    let env = Env::default();
    env.mock_all_auths();

    let (client_addr, freelancer_addr, token_admin, _token_client, client, contract_id) =
        setup_revocable_escrow(&env);

    client.mark_delivered(&freelancer_addr, &0u32);
    token_admin.set_authorized(&freelancer_addr, &false);
    client.approve_milestone(&client_addr, &0u32);

    assert_eq!(
        client.try_withdraw_to(&freelancer_addr, &contract_id),
        Err(Ok(Error::InvalidAddress))
    );
}

/// The credit path must also run when the escrow holds more than the payout,
/// e.g. after a direct transfer to the contract (#1022).
#[test]
fn test_payout_is_credited_while_the_escrow_holds_more_than_it() {
    let env = Env::default();
    env.mock_all_auths();

    let (client_addr, freelancer_addr, token_admin, token_client, client, contract_id) =
        setup_revocable_escrow(&env);
    token_admin.mint(&contract_id, &500);

    client.mark_delivered(&freelancer_addr, &0u32);
    token_admin.set_authorized(&freelancer_addr, &false);
    client.approve_milestone(&client_addr, &0u32);
    assert_eq!(token_client.balance(&contract_id), 1_500);

    token_admin.set_authorized(&freelancer_addr, &true);
    client.withdraw(&freelancer_addr);
    assert_eq!(token_client.balance(&freelancer_addr), 1_000);
    assert_eq!(token_client.balance(&contract_id), 500);
}

#[test]
fn test_withdraw_to_rejects_zero_address_recipient() {
    let env = Env::default();
    env.mock_all_auths();

    let (client_addr, freelancer_addr, token_admin, token_client, client, contract_id) =
        setup_revocable_escrow(&env);

    client.mark_delivered(&freelancer_addr, &0u32);
    token_admin.set_authorized(&freelancer_addr, &false);
    client.approve_milestone(&client_addr, &0u32);

    for zero in [
        "GAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAWHF",
        "CAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAABSC4",
    ] {
        assert_eq!(
            client.try_withdraw_to(&freelancer_addr, &Address::from_str(&env, zero)),
            Err(Ok(Error::InvalidAddress))
        );
    }
    // The credit is untouched.
    assert_eq!(token_client.balance(&contract_id), 1_000);
}

#[test]
fn test_withdraw_to_requires_caller_authorization() {
    let env = Env::default();
    env.mock_all_auths();

    let (client_addr, freelancer_addr, token_admin, token_client, client, contract_id) =
        setup_revocable_escrow(&env);
    let new_addr = Address::generate(&env);

    client.mark_delivered(&freelancer_addr, &0u32);
    token_admin.set_authorized(&freelancer_addr, &false);
    client.approve_milestone(&client_addr, &0u32);

    // Drop the blanket mock: nobody has signed the next call.
    env.set_auths(&[]);
    assert!(client.try_withdraw_to(&freelancer_addr, &new_addr).is_err());

    assert_eq!(token_client.balance(&new_addr), 0);
    assert_eq!(token_client.balance(&contract_id), 1_000);
    env.as_contract(&contract_id, || {
        assert_eq!(
            env.storage()
                .persistent()
                .get::<_, i128>(&DataKey::Owed(freelancer_addr.clone())),
            Some(1_000)
        );
    });
}

#[test]
fn test_withdraw_to_publishes_withdraw_event() {
    let env = Env::default();
    env.mock_all_auths();

    let (client_addr, freelancer_addr, token_admin, token_client, client, contract_id) =
        setup_revocable_escrow(&env);
    let new_addr = Address::generate(&env);

    client.mark_delivered(&freelancer_addr, &0u32);
    token_admin.set_authorized(&freelancer_addr, &false);
    client.approve_milestone(&client_addr, &0u32);

    client.withdraw_to(&freelancer_addr, &new_addr);

    let events = crate::all_event_tuples(&env);
    let (event_contract, topics, data) = events.last().expect("event was emitted").clone();
    assert_eq!(event_contract, contract_id);

    // Topics: event name, caller, counterparty.
    assert_eq!(topics.len(), 3);
    let name: Symbol = topics.get(0).unwrap().try_into_val(&env).unwrap();
    let caller: Address = topics.get(1).unwrap().try_into_val(&env).unwrap();
    let counterparty: Address = topics.get(2).unwrap().try_into_val(&env).unwrap();
    assert_eq!(name, symbol_short!("withdraw"));
    assert_eq!(caller, freelancer_addr);
    assert_eq!(counterparty, client_addr);

    // Body: recipient, token and amount.
    let body: WithdrawnEvent = data.try_into_val(&env).unwrap();
    assert_eq!(
        body,
        WithdrawnEvent {
            recipient: new_addr,
            token: token_client.address.clone(),
            amount: 1_000,
        }
    );
}
