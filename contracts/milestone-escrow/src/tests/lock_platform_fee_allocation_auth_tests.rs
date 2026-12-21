#![cfg(test)]
//! Authorization and rejection coverage for `lock_platform_fee_allocation`
//! (issue #1211).
//!
//! The endpoint is guarded by `require_role(FeeManager)`: the FeeManager
//! delegate holds the role once assigned, otherwise the stored admin does.
//! Each rejected call must return `Unauthorized`, leave the allocation
//! unlocked and publish no `pf_lock` event.
//!
//! Note: the host keeps events for the most recent top-level invocation only.
//! Each test therefore reads the events immediately after the call under test
//! and before any other contract call (such as reading the allocation).

use super::*;
use crate::{AdminRole, Error, MilestoneEscrowClient, PlatformFeeAllocationLockedEvent};
use soroban_sdk::{symbol_short, vec, Address, Env, Symbol, TryIntoVal, Val};

/// A funded escrow with a known fee allocation configured and still unlocked.
fn setup(env: &Env) -> (Address, MilestoneEscrowClient<'_>) {
    env.mock_all_auths();
    let (_, _, _, admin_addr, _, _, escrow) = setup_funded_escrow(env, vec![env, 1_000_i128]);
    escrow.set_platform_fee_allocation(&admin_addr, &2_000_u32, &7_000_u32, &1_000_u32);
    let allocation = escrow.get_platform_fee_allocation();
    assert!(
        !allocation.locked,
        "precondition: allocation starts unlocked"
    );
    (admin_addr, escrow)
}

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

/// A fresh address without the FeeManager role is rejected, publishes no
/// `pf_lock` event and leaves the allocation unlocked.
#[test]
fn lock_platform_fee_fresh_address_gets_unauthorized_and_no_event() {
    let env = Env::default();
    let (_, escrow) = setup(&env);
    let attacker = Address::generate(&env);

    assert_eq!(
        escrow.try_lock_platform_fee_allocation(&attacker),
        Err(Ok(Error::Unauthorized))
    );
    assert!(
        events_with_topic(&env, symbol_short!("pf_lock")).is_empty(),
        "rejected call must not publish pf_lock"
    );
    assert!(
        !escrow.get_platform_fee_allocation().locked,
        "rejected call must leave the allocation unlocked"
    );
}

/// After delegating FeeManager, the root admin loses the role and gets
/// `Unauthorized`; the delegate succeeds, locks the allocation and emits
/// exactly one `pf_lock` event with the full payload.
#[test]
fn lock_platform_fee_admin_rejected_after_delegation_and_delegate_succeeds() {
    let env = Env::default();
    let (admin_addr, escrow) = setup(&env);
    let delegate = Address::generate(&env);
    escrow.set_admin_role(&admin_addr, &AdminRole::FeeManager, &delegate);

    assert_eq!(
        escrow.try_lock_platform_fee_allocation(&admin_addr),
        Err(Ok(Error::Unauthorized))
    );
    assert!(
        events_with_topic(&env, symbol_short!("pf_lock")).is_empty(),
        "rejected admin call must not publish pf_lock"
    );
    assert!(
        !escrow.get_platform_fee_allocation().locked,
        "rejected admin call must leave the allocation unlocked"
    );

    escrow.lock_platform_fee_allocation(&delegate);

    // Read events before any other contract call clears the event buffer.
    let events = events_with_topic(&env, symbol_short!("pf_lock"));
    assert_eq!(
        events.len(),
        1,
        "delegate must publish exactly one pf_lock event"
    );
    let (_, topics, data) = events.last().expect("pf_lock event was emitted");
    assert_eq!(topics.len(), 1);
    let topic: Symbol = topics.get(0).unwrap().try_into_val(&env).unwrap();
    assert_eq!(topic, symbol_short!("pf_lock"));
    let payload: PlatformFeeAllocationLockedEvent = data.try_into_val(&env).unwrap();
    assert_eq!(
        payload,
        PlatformFeeAllocationLockedEvent {
            admin: delegate.clone(),
            client_bps: 2_000,
            freelancer_bps: 7_000,
            treasury_bps: 1_000,
        }
    );

    assert!(escrow.get_platform_fee_allocation().locked);
}

/// A delegate of another role (Operator or Resolver) does not hold FeeManager:
/// the call is rejected, publishes no `pf_lock` event and leaves the
/// allocation unlocked.
#[test]
fn lock_platform_fee_other_role_delegates_rejected() {
    for role in [AdminRole::Operator, AdminRole::Resolver] {
        let env = Env::default();
        let (admin_addr, escrow) = setup(&env);
        let delegate = Address::generate(&env);
        escrow.set_admin_role(&admin_addr, &role, &delegate);

        assert_eq!(
            escrow.try_lock_platform_fee_allocation(&delegate),
            Err(Ok(Error::Unauthorized))
        );
        assert!(
            events_with_topic(&env, symbol_short!("pf_lock")).is_empty(),
            "rejected delegate must not publish pf_lock"
        );
        assert!(
            !escrow.get_platform_fee_allocation().locked,
            "rejected delegate must leave the allocation unlocked"
        );
    }
}
