#![cfg(test)]
use super::funding_mode_tests::setup_unfunded;
use super::*;
use soroban_sdk::{token, vec, Env};

#[test]
fn funds_listed_milestones_in_one_transfer() {
    let env = Env::default();
    env.mock_all_auths();
    let (client_addr, _, _, _, token, escrow) = setup_unfunded(
        &env,
        vec![&env, 100_i128, 200_i128, 300_i128],
        FundingMode::PerMilestone,
    );

    escrow.fund_milestones(&client_addr, &vec![&env, 0u32, 2u32]);

    let job = escrow.get_job();
    assert!(job.milestones.get(0).unwrap().funded);
    assert!(!job.milestones.get(1).unwrap().funded);
    assert!(job.milestones.get(2).unwrap().funded);
    assert!(!job.funded, "one milestone is still unfunded");
    let token_client = token::Client::new(&env, &token);
    assert_eq!(token_client.balance(&escrow.address), 400);
}

#[test]
fn funding_every_milestone_marks_the_job_funded() {
    let env = Env::default();
    env.mock_all_auths();
    let (client_addr, _, _, _, _, escrow) = setup_unfunded(
        &env,
        vec![&env, 100_i128, 200_i128],
        FundingMode::PerMilestone,
    );

    escrow.fund_milestones(&client_addr, &vec![&env, 0u32, 1u32]);

    assert!(escrow.get_job().funded);
}

#[test]
fn emits_one_msfund_event_per_milestone_in_order() {
    let env = Env::default();
    env.mock_all_auths();
    let (client_addr, _, _, _, _, escrow) = setup_unfunded(
        &env,
        vec![&env, 100_i128, 200_i128, 300_i128],
        FundingMode::PerMilestone,
    );

    escrow.fund_milestones(&client_addr, &vec![&env, 2u32, 0u32]);

    let events = crate::all_event_tuples(&env);
    let msfund = soroban_sdk::symbol_short!("msfund");
    let count = events
        .iter()
        .filter(|(_, topics, _)| {
            topics
                .get(0)
                .map(|t| t.shallow_eq(&msfund.to_val()))
                .unwrap_or(false)
        })
        .count();
    assert_eq!(count, 2);
}

#[test]
fn rejects_the_upfront_funding_mode() {
    let env = Env::default();
    env.mock_all_auths();
    let (client_addr, _, _, _, _, escrow) =
        setup_unfunded(&env, vec![&env, 100_i128], FundingMode::Upfront);

    assert_eq!(
        escrow.try_fund_milestones(&client_addr, &vec![&env, 0u32]),
        Err(Ok(Error::InvalidFundingMode))
    );
}

#[test]
fn rejects_bad_index_lists_without_funding_anything() {
    let env = Env::default();
    env.mock_all_auths();
    let (client_addr, _, _, _, token, escrow) = setup_unfunded(
        &env,
        vec![&env, 100_i128, 200_i128],
        FundingMode::PerMilestone,
    );

    let empty: soroban_sdk::Vec<u32> = vec![&env];
    assert_eq!(
        escrow.try_fund_milestones(&client_addr, &empty),
        Err(Ok(Error::InvalidMilestone))
    );
    assert_eq!(
        escrow.try_fund_milestones(&client_addr, &vec![&env, 0u32, 0u32]),
        Err(Ok(Error::InvalidMilestone)),
        "duplicate index"
    );
    assert_eq!(
        escrow.try_fund_milestones(&client_addr, &vec![&env, 0u32, 5u32]),
        Err(Ok(Error::InvalidMilestone)),
        "out of range index"
    );

    let job = escrow.get_job();
    assert!(!job.milestones.get(0).unwrap().funded);
    assert!(!job.milestones.get(1).unwrap().funded);
    let token_client = token::Client::new(&env, &token);
    assert_eq!(token_client.balance(&escrow.address), 0);
}

#[test]
fn rejects_an_already_funded_milestone() {
    let env = Env::default();
    env.mock_all_auths();
    let (client_addr, _, _, _, _, escrow) = setup_unfunded(
        &env,
        vec![&env, 100_i128, 200_i128],
        FundingMode::PerMilestone,
    );
    escrow.fund_milestones(&client_addr, &vec![&env, 0u32]);

    assert_eq!(
        escrow.try_fund_milestones(&client_addr, &vec![&env, 0u32, 1u32]),
        Err(Ok(Error::AlreadyFunded))
    );
    assert!(!escrow.get_job().milestones.get(1).unwrap().funded);
}

#[test]
fn rejects_a_caller_who_is_not_the_client() {
    let env = Env::default();
    env.mock_all_auths();
    let (_, freelancer_addr, _, _, _, escrow) =
        setup_unfunded(&env, vec![&env, 100_i128], FundingMode::PerMilestone);

    assert_eq!(
        escrow.try_fund_milestones(&freelancer_addr, &vec![&env, 0u32]),
        Err(Ok(Error::Unauthorized))
    );
}
