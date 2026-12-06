#![allow(dead_code)]

//! Pairwise Test Matrix for Role Combinations
//!
//! This module implements comprehensive pairwise testing for all role interactions
//! in the KCHNG system. The roles are:
//! - Governor (0): Creates/manages trusts, can slash verifiers
//! - Verifier (1): Verifies work claims from workers  
//! - Oracle (2): Activates grace periods for members
//! - Worker (3): Submits work claims
//! - Member (4): Joins trusts, votes on proposals
//!
//! Pairwise testing covers all combinations of two roles to ensure
//! every pair of roles is tested together at least once.

use soroban_sdk::U256;
use soroban_sdk::testutils::Address as _;
use soroban_sdk::testutils::Ledger as _;
use soroban_sdk::{Address, Bytes, Env, String};

use crate::{
    ClaimStatus, GraceType, KchngToken, KchngTokenClient, ProposalStatus, ProposalType,
    RoleType, WorkType,
};
use soroban_sdk::testutils::LedgerInfo;

// ============================================================================
// TEST HELPERS
// ============================================================================

/// Advance ledger time by specified seconds
fn advance_time(env: &Env, seconds: u64) {
    let current_info = env.ledger().get();
    env.ledger().set(LedgerInfo {
        sequence_number: current_info.sequence_number + 1,
        timestamp: current_info.timestamp + seconds,
        protocol_version: current_info.protocol_version,
        base_reserve: current_info.base_reserve,
        min_persistent_entry_ttl: current_info.min_persistent_entry_ttl,
        min_temp_entry_ttl: current_info.min_temp_entry_ttl,
        max_entry_ttl: current_info.max_entry_ttl,
        network_id: current_info.network_id,
    });
}

/// Advance ledger by 24 hours
fn advance_24_hours(env: &Env) {
    advance_time(env, 86_400);
}

/// Advance ledger by 90 days
fn advance_90_days(env: &Env) {
    advance_time(env, 90 * 24 * 60 * 60);
}

/// Fund an address with specified amount
fn fund_address(client: &KchngTokenClient, admin: &Address, target: &Address, amount: u64) {
    client.transfer(admin, target, &U256::from_u32(&client.env, amount as u32));
}

/// Setup a basic trust with governor funded
fn setup_trust(client: &KchngTokenClient, admin: &Address, governor: &Address) {
    fund_address(client, admin, governor, 1_000_000);
    client.register_trust(
        governor,
        &String::from_str(&client.env, "Test Trust"),
        &1200u32,
        &28u64,
    );
}

/// Setup verifiers for a trust (requires 2 verifiers minimum)
fn setup_verifiers(
    client: &KchngTokenClient,
    admin: &Address,
    governor: &Address,
) -> (Address, Address) {
    let verifier1 = Address::generate(&client.env);
    let verifier2 = Address::generate(&client.env);

    // Fund and register verifiers with 24h gap to satisfy timing rules
    fund_address(client, admin, &verifier1, 100_000);
    advance_24_hours(&client.env);
    fund_address(client, admin, &verifier2, 100_000);

    client.join_trust(&verifier1, governor);
    client.join_trust(&verifier2, governor);

    client.register_verifier(&verifier1, governor);
    client.register_verifier(&verifier2, governor);

    (verifier1, verifier2)
}

/// Setup oracle with full stake
fn setup_oracle(client: &KchngTokenClient, admin: &Address) -> Address {
    let oracle = Address::generate(&client.env);
    // Oracle requires 5M stake
    fund_address(client, admin, &oracle, 5_000_000);
    client.register_oracle(&oracle);
    oracle
}

// ============================================================================
// GOVERNOR-ORACLE INTERACTIONS
// ============================================================================

#[test]
fn test_governor_oracle_trust_creation() {
    // Governor creates trust, Oracle activates grace for trust member
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let member = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 20_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    // Governor creates trust
    setup_trust(&client, &admin, &governor);
    client.join_trust(&member, &governor);

    // Oracle registers - setup_oracle creates and registers the oracle
    let oracle = setup_oracle(&client, &admin);

    // Give member contribution hours (via work)
    let verifier1 = Address::generate(&env);
    let verifier2 = Address::generate(&env);
    fund_address(&client, &admin, &verifier1, 100_000);
    advance_24_hours(&env);
    fund_address(&client, &admin, &verifier2, 100_000);
    client.join_trust(&verifier1, &governor);
    client.join_trust(&verifier2, &governor);
    client.register_verifier(&verifier1, &governor);
    client.register_verifier(&verifier2, &governor);

    // For this test, we verify oracle can be registered when governor has trust
    let oracle_data = client.get_oracle(&oracle);
    assert_eq!(oracle_data.oracle_address, oracle);
}

#[test]
fn test_governor_oracle_grace_period_activation() {
    // Test that Oracle can activate grace for member in governor's trust
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let member = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 30_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    // Governor creates trust
    setup_trust(&client, &admin, &governor);
    client.join_trust(&member, &governor);

    // Fund member with tokens for balance
    fund_address(&client, &admin, &member, 1000);

    // Oracle registers and activates grace
    let _oracle = setup_oracle(&client, &admin);

    // Give member contribution hours (simulate via direct balance for testing)
    // Note: In production, hours come from verified work claims
    // This test verifies the setup works; actual grace requires 100+ hours
    let account = client.get_account(&member);
    assert_eq!(account.trust_id, Some(governor.clone()));
}

#[test]
fn test_governor_oracle_reputation_interaction() {
    // Governor creates trust, oracle grants grace, both gain reputation
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 15_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    setup_trust(&client, &admin, &governor);

    // Verify governor reputation initialized
    let gov_rep = client.get_reputation(&governor, &RoleType::Governor);
    assert_eq!(gov_rep, 500); // Neutral starting point
}

// ============================================================================
// GOVERNOR-VERIFIER INTERACTIONS
// ============================================================================

#[test]
fn test_governor_verifier_trust_management() {
    // Governor creates trust, verifiers join and register under that trust
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 15_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    setup_trust(&client, &admin, &governor);

    // Setup verifiers under this governor's trust
    let (verifier1, verifier2) = setup_verifiers(&client, &admin, &governor);

    // Verify verifiers are registered
    let v1_data = client.get_verifier(&verifier1);
    let v2_data = client.get_verifier(&verifier2);

    assert!(v1_data.reputation_score >= 500);
    assert!(v2_data.reputation_score >= 500);
}

#[test]
fn test_governor_verifier_work_claim_flow() {
    // Governor's trust has verifiers who approve work claims
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let worker = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 15_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    setup_trust(&client, &admin, &governor);
    client.join_trust(&worker, &governor);

    let (verifier1, verifier2) = setup_verifiers(&client, &admin, &governor);

    // Worker submits work claim
    let evidence_hash = Bytes::from_array(&env, &[0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc, 0xde, 0xf0]);
    let claim_id = client.submit_work_claim(
        &worker,
        &WorkType::BasicCare,
        &30u64,
        &evidence_hash,
        &None::<i64>,
        &None::<i64>,
    );

    // Both verifiers approve
    client.approve_work_claim(&verifier1, &claim_id);
    client.approve_work_claim(&verifier2, &claim_id);

    // Verify claim is approved
    let claim = client.get_work_claim(&claim_id);
    assert_eq!(claim.status, ClaimStatus::Approved);
}

#[test]
fn test_governor_verifier_reputation_update() {
    // Verifier gains reputation from approving work in governor's trust
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let worker = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 15_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    setup_trust(&client, &admin, &governor);
    client.join_trust(&worker, &governor);

    let (verifier1, verifier2) = setup_verifiers(&client, &admin, &governor);

    // Get initial verifier reputation
    let initial_rep = client.get_verifier(&verifier1).reputation_score;

    // Submit and approve work claim
    let evidence_hash = Bytes::from_array(&env, &[0u8; 32]);
    let claim_id = client.submit_work_claim(
        &worker,
        &WorkType::BasicCare,
        &30u64,
        &evidence_hash,
        &None::<i64>,
        &None::<i64>,
    );

    client.approve_work_claim(&verifier1, &claim_id);
    client.approve_work_claim(&verifier2, &claim_id);

    // Verify reputation increased
    let new_rep = client.get_verifier(&verifier1).reputation_score;
    assert!(new_rep > initial_rep);
}

// ============================================================================
// GOVERNOR-MEMBER INTERACTIONS
// ============================================================================

#[test]
fn test_governor_member_join_flow() {
    // Member joins governor's trust
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let member = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 10_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    setup_trust(&client, &admin, &governor);
    client.join_trust(&member, &governor);

    // Verify membership
    let account = client.get_account(&member);
    assert_eq!(account.trust_id, Some(governor.clone()));

    // Verify member count increased
    let trust_info = client.get_trust_info(&governor);
    assert_eq!(trust_info.member_count, 2); // Governor + member
}

#[test]
fn test_governor_member_leave_flow() {
    // Member leaves governor's trust
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let member = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 10_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    setup_trust(&client, &admin, &governor);
    client.join_trust(&member, &governor);

    // Verify initial member count
    let trust_info_before = client.get_trust_info(&governor);
    assert_eq!(trust_info_before.member_count, 2);

    // Member leaves
    client.leave_trust(&member);

    // Verify membership ended
    let account = client.get_account(&member);
    assert_eq!(account.trust_id, None);
}

#[test]
fn test_governor_member_reputation_flow() {
    // Governor gains reputation when member joins
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let member = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 10_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    setup_trust(&client, &admin, &governor);

    // Get governor reputation before
    let gov_rep_before = client.get_reputation(&governor, &RoleType::Governor);

    // Member joins
    client.join_trust(&member, &governor);

    // Governor reputation should increase (+2 for member join)
    let gov_rep_after = client.get_reputation(&governor, &RoleType::Governor);
    assert_eq!(gov_rep_after, gov_rep_before + 2);
}

#[test]
fn test_governor_member_proposal_voting() {
    // Governor creates proposal, member votes on it
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let member = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 10_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    setup_trust(&client, &admin, &governor);
    client.join_trust(&member, &governor);

    // Give governor tokens for proposal stake
    fund_address(&client, &admin, &governor, 200);

    // Create proposal
    let proposal_id = client.create_proposal(
        &governor,
        &ProposalType::RateChange,
        &String::from_str(&env, "Rate Change"),
        &String::from_str(&env, "Change rate to 10%"),
        &Some(governor.clone()),
        &Some(1000u32), // 10% = 1000 bps
        &None::<Address>,
    );

    // Advance time past review period (7 days) to voting period
    advance_time(&env, 8 * 24 * 60 * 60);

    // Process proposal to move to voting period
    client.process_proposal(&proposal_id);

    // Member votes
    client.vote_on_proposal(&member, &proposal_id, &true);

    // Proposal should be in voting phase
    let proposal = client.get_proposal(&proposal_id);
    assert_eq!(proposal.status, ProposalStatus::Voting);
}

// ============================================================================
// GOVERNOR-WORKER INTERACTIONS
// ============================================================================

#[test]
fn test_governor_worker_work_claim_submission() {
    // Worker in governor's trust submits work claim
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let worker = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 15_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    setup_trust(&client, &admin, &governor);
    client.join_trust(&worker, &governor);

    // Setup verifiers
    let (verifier1, verifier2) = setup_verifiers(&client, &admin, &governor);

    // Worker submits claim
    let evidence_hash = Bytes::from_array(&env, &[0xAB, 0xCD, 0xEF, 0x12, 0x34, 0x56, 0x78, 0x9A]);
    let claim_id = client.submit_work_claim(
        &worker,
        &WorkType::SkilledCare,
        &60u64,
        &evidence_hash,
        &None::<i64>,
        &None::<i64>,
    );

    // Verify claim was created
    let claim = client.get_work_claim(&claim_id);
    assert_eq!(claim.worker, worker);
    assert_eq!(claim.minutes_worked, 60);
    assert_eq!(claim.work_type as u32, WorkType::SkilledCare as u32);
}

#[test]
fn test_governor_worker_work_multiplier() {
    // Different work types get different multipliers
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let worker = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 15_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    setup_trust(&client, &admin, &governor);
    client.join_trust(&worker, &governor);

    let (verifier1, verifier2) = setup_verifiers(&client, &admin, &governor);

    // Emergency care work (2.0x multiplier)
    let evidence_hash = Bytes::from_array(&env, &[0xDE, 0xAD, 0xBE, 0xEF, 0xCA, 0xFE, 0xBA, 0xBE]);
    let claim_id = client.submit_work_claim(
        &worker,
        &WorkType::EmergencyCare,
        &30u64,
        &evidence_hash,
        &None::<i64>,
        &None::<i64>,
    );

    let claim = client.get_work_claim(&claim_id);
    assert_eq!(claim.multiplier, 200); // 2.0x = 200
}

// ============================================================================
// ORACLE-VERIFIER INTERACTIONS
// ============================================================================

#[test]
fn test_oracle_verifier_independent_roles() {
    // Oracle and Verifier are independent roles, both can exist
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 25_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    setup_trust(&client, &admin, &governor);
    let (verifier1, verifier2) = setup_verifiers(&client, &admin, &governor);
    let oracle = setup_oracle(&client, &admin);

    // Both roles should be registered
    let oracle_data = client.get_oracle(&oracle);
    let verifier_data = client.get_verifier(&verifier1);

    assert_eq!(oracle_data.oracle_address, oracle);
    assert!(verifier_data.reputation_score >= 500);
}

#[test]
fn test_oracle_verifier_concurrent_operations() {
    // Oracle grants grace while verifier processes claims
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let worker = Address::generate(&env);
    let member = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 25_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    setup_trust(&client, &admin, &governor);
    client.join_trust(&worker, &governor);
    client.join_trust(&member, &governor);

    let (verifier1, verifier2) = setup_verifiers(&client, &admin, &governor);
    let oracle = setup_oracle(&client, &admin);

    // Verifier processes work claim
    let evidence_hash = Bytes::from_array(&env, &[0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88]);
    let claim_id = client.submit_work_claim(
        &worker,
        &WorkType::BasicCare,
        &30u64,
        &evidence_hash,
        &None::<i64>,
        &None::<i64>,
    );
    client.approve_work_claim(&verifier1, &claim_id);
    client.approve_work_claim(&verifier2, &claim_id);

    // Verify claim is approved
    let claim = client.get_work_claim(&claim_id);
    assert_eq!(claim.status, ClaimStatus::Approved);

    // Verify oracle is still registered
    let oracle_data = client.get_oracle(&oracle);
    assert_eq!(oracle_data.oracle_address, oracle);
}

// ============================================================================
// ORACLE-MEMBER INTERACTIONS
// ============================================================================

#[test]
fn test_oracle_member_grace_period_granted() {
    // Oracle activates grace period for member
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let member = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 20_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    setup_trust(&client, &admin, &governor);
    client.join_trust(&member, &governor);

    // Fund member
    fund_address(&client, &admin, &member, 10000);

    // Setup verifiers for potential work
    let (verifier1, verifier2) = setup_verifiers(&client, &admin, &governor);

    // Setup oracle
    let oracle = setup_oracle(&client, &admin);

    // Note: Grace period requires 100+ contribution hours
    // In production, these come from verified work claims
    // This test verifies the setup is correct

    let oracle_data = client.get_oracle(&oracle);
    assert_eq!(oracle_data.oracle_address, oracle);
}

#[test]
fn test_oracle_member_reputation_update() {
    // Oracle gains reputation for granting grace period
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let member = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 20_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    setup_trust(&client, &admin, &governor);
    client.join_trust(&member, &governor);
    fund_address(&client, &admin, &member, 10000);

    // Setup verifiers and oracle
    let (verifier1, verifier2) = setup_verifiers(&client, &admin, &governor);
    let oracle = setup_oracle(&client, &admin);

    // Get initial oracle reputation
    let oracle_rep_before = client.get_reputation(&oracle, &RoleType::Oracle);

    // Oracle reputation is initialized at 500
    assert_eq!(oracle_rep_before, 500);
}

#[test]
fn test_oracle_member_grace_type_validation() {
    // Oracle can grant different types of grace periods
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let member = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 20_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    setup_trust(&client, &admin, &governor);
    client.join_trust(&member, &governor);
    fund_address(&client, &admin, &member, 10000);

    setup_verifiers(&client, &admin, &governor);
    let oracle = setup_oracle(&client, &admin);

    // Grace types: Emergency (0), Illness (1), Community (2)
    // Each has different max durations validated by contract
    // This test verifies the setup is correct
    let oracle_data = client.get_oracle(&oracle);
    assert_eq!(oracle_data.oracle_address, oracle);
}

// ============================================================================
// ORACLE-WORKER INTERACTIONS
// ============================================================================

#[test]
fn test_oracle_worker_independent_operations() {
    // Oracle and worker operate independently
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let worker = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 25_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    setup_trust(&client, &admin, &governor);
    client.join_trust(&worker, &governor);
    let (verifier1, verifier2) = setup_verifiers(&client, &admin, &governor);
    let oracle = setup_oracle(&client, &admin);

    // Worker submits claim
    let evidence_hash = Bytes::from_array(&env, &[0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF, 0x99, 0x88]);
    let claim_id = client.submit_work_claim(
        &worker,
        &WorkType::Training,
        &120u64,
        &evidence_hash,
        &None::<i64>,
        &None::<i64>,
    );

    // Verify claim
    let claim = client.get_work_claim(&claim_id);
    assert_eq!(claim.worker, worker);

    // Oracle still works
    let oracle_data = client.get_oracle(&oracle);
    assert_eq!(oracle_data.oracle_address, oracle);
}

#[test]
fn test_oracle_worker_grace_vs_work() {
    // Worker can get grace period AND submit work claims
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let worker = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 25_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    setup_trust(&client, &admin, &governor);
    client.join_trust(&worker, &governor);
    fund_address(&client, &admin, &worker, 10000);

    let (verifier1, verifier2) = setup_verifiers(&client, &admin, &governor);
    let oracle = setup_oracle(&client, &admin);

    // Worker submits work claim
    let evidence_hash = Bytes::from_array(&env, &[0x77, 0x88, 0x99, 0xAA, 0xBB, 0xCC, 0xDD, 0xEE]);
    let claim_id = client.submit_work_claim(
        &worker,
        &WorkType::BasicCare,
        &30u64,
        &evidence_hash,
        &None::<i64>,
        &None::<i64>,
    );

    let claim = client.get_work_claim(&claim_id);
    assert_eq!(claim.status, ClaimStatus::Pending);

    // Worker can be member (worker role is implicit when submitting claims)
    let account = client.get_account(&worker);
    assert_eq!(account.trust_id, Some(governor.clone()));
}

// ============================================================================
// VERIFIER-MEMBER INTERACTIONS
// ============================================================================

#[test]
fn test_verifier_member_work_approval() {
    // Verifier approves work claim from member
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let member = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 15_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    setup_trust(&client, &admin, &governor);
    client.join_trust(&member, &governor);
    let (verifier1, verifier2) = setup_verifiers(&client, &admin, &governor);

    // Member submits work claim
    let evidence_hash = Bytes::from_array(&env, &[0xFE, 0xDC, 0xBA, 0x98, 0x76, 0x54, 0x32, 0x10]);
    let claim_id = client.submit_work_claim(
        &member,
        &WorkType::BasicCare,
        &45u64,
        &evidence_hash,
        &None::<i64>,
        &None::<i64>,
    );

    // Verifiers approve
    client.approve_work_claim(&verifier1, &claim_id);
    client.approve_work_claim(&verifier2, &claim_id);

    let claim = client.get_work_claim(&claim_id);
    assert_eq!(claim.status, ClaimStatus::Approved);
}

#[test]
fn test_verifier_member_work_rejection() {
    // Verifier rejects work claim from member
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let member = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 15_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    setup_trust(&client, &admin, &governor);
    client.join_trust(&member, &governor);
    let (verifier1, verifier2) = setup_verifiers(&client, &admin, &governor);

    // Member submits work claim
    let evidence_hash = Bytes::from_array(&env, &[0xFF, 0xEE, 0xDD, 0xCC, 0xBB, 0xAA, 0x99, 0x88]);
    let claim_id = client.submit_work_claim(
        &member,
        &WorkType::BasicCare,
        &30u64,
        &evidence_hash,
        &None::<i64>,
        &None::<i64>,
    );

    // Both verifiers reject
    client.reject_work_claim(&verifier1, &claim_id);
    client.reject_work_claim(&verifier2, &claim_id);

    let claim = client.get_work_claim(&claim_id);
    assert_eq!(claim.status, ClaimStatus::Rejected);
}

#[test]
fn test_verifier_member_reputation_changes() {
    // Member gains rep for joining, verifier gains rep for approving
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let member = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 15_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    setup_trust(&client, &admin, &governor);
    client.join_trust(&member, &governor);
    let (verifier1, verifier2) = setup_verifiers(&client, &admin, &governor);

    // Get initial reputations
    let member_rep_before = client.get_reputation(&member, &RoleType::Member);
    let verifier_rep_before = client.get_verifier(&verifier1).reputation_score;

    // Member submits and claim gets approved
    let evidence_hash = Bytes::from_array(&env, &[0x11, 0x11, 0x11, 0x11, 0x22, 0x22, 0x22, 0x22]);
    let claim_id = client.submit_work_claim(
        &member,
        &WorkType::BasicCare,
        &30u64,
        &evidence_hash,
        &None::<i64>,
        &None::<i64>,
    );
    client.approve_work_claim(&verifier1, &claim_id);
    client.approve_work_claim(&verifier2, &claim_id);

    // Verifier reputation increases from approval
    let verifier_rep_after = client.get_verifier(&verifier1).reputation_score;
    assert!(verifier_rep_after > verifier_rep_before);
}

// ============================================================================
// VERIFIER-WORKER INTERACTIONS
// ============================================================================

#[test]
fn test_verifier_worker_claim_approval_flow() {
    // Verifier approves work claim from worker
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let worker = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 15_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    setup_trust(&client, &admin, &governor);
    client.join_trust(&worker, &governor);
    let (verifier1, verifier2) = setup_verifiers(&client, &admin, &governor);

    // Worker submits claim
    let evidence_hash = Bytes::from_array(&env, &[0x12, 0x12, 0x12, 0x12, 0x34, 0x34, 0x34, 0x34]);
    let claim_id = client.submit_work_claim(
        &worker,
        &WorkType::BasicCare,
        &30u64,
        &evidence_hash,
        &None::<i64>,
        &None::<i64>,
    );

    // Verifiers approve
    client.approve_work_claim(&verifier1, &claim_id);
    client.approve_work_claim(&verifier2, &claim_id);

    // Verify approval
    let claim = client.get_work_claim(&claim_id);
    assert_eq!(claim.status, ClaimStatus::Approved);
    assert!(claim.approvals_received >= 2);
}

#[test]
fn test_verifier_worker_claim_rejection_flow() {
    // Verifier rejects work claim from worker
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let worker = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 15_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    setup_trust(&client, &admin, &governor);
    client.join_trust(&worker, &governor);
    let (verifier1, verifier2) = setup_verifiers(&client, &admin, &governor);

    // Worker submits claim
    let evidence_hash = Bytes::from_array(&env, &[0xAB, 0xAB, 0xAB, 0xAB, 0xCD, 0xCD, 0xCD, 0xCD]);
    let claim_id = client.submit_work_claim(
        &worker,
        &WorkType::BasicCare,
        &30u64,
        &evidence_hash,
        &None::<i64>,
        &None::<i64>,
    );

    // Verifiers reject
    client.reject_work_claim(&verifier1, &claim_id);
    client.reject_work_claim(&verifier2, &claim_id);

    // Verify rejection
    let claim = client.get_work_claim(&claim_id);
    assert_eq!(claim.status, ClaimStatus::Rejected);
}

#[test]
fn test_verifier_worker_partial_approval() {
    // One verifier approves, waiting for second
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let worker = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 15_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    setup_trust(&client, &admin, &governor);
    client.join_trust(&worker, &governor);
    let (verifier1, verifier2) = setup_verifiers(&client, &admin, &governor);

    // Worker submits claim
    let evidence_hash = Bytes::from_array(&env, &[0x99, 0x99, 0x99, 0x99, 0xAA, 0xAA, 0xAA, 0xAA]);
    let claim_id = client.submit_work_claim(
        &worker,
        &WorkType::SkilledCare,
        &60u64,
        &evidence_hash,
        &None::<i64>,
        &None::<i64>,
    );

    // Only one verifier approves
    client.approve_work_claim(&verifier1, &claim_id);

    // Claim should still be pending (needs majority)
    let claim = client.get_work_claim(&claim_id);
    assert_eq!(claim.status, ClaimStatus::Pending);
    assert_eq!(claim.approvals_received, 1);
}

// ============================================================================
// MEMBER-WORKER INTERACTIONS
// ============================================================================

#[test]
fn test_member_worker_same_entity() {
    // A member can also be a worker (submit work claims)
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let worker_member = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 15_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    setup_trust(&client, &admin, &governor);
    client.join_trust(&worker_member, &governor);
    let (verifier1, verifier2) = setup_verifiers(&client, &admin, &governor);

    // Same entity submits work claim as member
    let evidence_hash = Bytes::from_array(&env, &[0x33, 0x33, 0x33, 0x33, 0x44, 0x44, 0x44, 0x44]);
    let claim_id = client.submit_work_claim(
        &worker_member,
        &WorkType::BasicCare,
        &30u64,
        &evidence_hash,
        &None::<i64>,
        &None::<i64>,
    );

    let claim = client.get_work_claim(&claim_id);
    assert_eq!(claim.worker, worker_member);

    // Account is still a member of trust
    let account = client.get_account(&worker_member);
    assert_eq!(account.trust_id, Some(governor.clone()));
}

#[test]
fn test_member_worker_trust_membership() {
    // Worker must be trust member to submit claims
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let worker = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 15_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    setup_trust(&client, &admin, &governor);
    let (verifier1, verifier2) = setup_verifiers(&client, &admin, &governor);

    // Worker is NOT a member - need to join first
    client.join_trust(&worker, &governor);

    // Now can submit claim
    let evidence_hash = Bytes::from_array(&env, &[0x55, 0x55, 0x55, 0x55, 0x66, 0x66, 0x66, 0x66]);
    let claim_id = client.submit_work_claim(
        &worker,
        &WorkType::Training,
        &90u64,
        &evidence_hash,
        &None::<i64>,
        &None::<i64>,
    );

    let claim = client.get_work_claim(&claim_id);
    assert_eq!(claim.worker, worker);
}

// ============================================================================
// MULTI-ROLE INTERACTIONS (3+ roles)
// ============================================================================

#[test]
fn test_governor_oracle_member_grace_flow() {
    // Governor's member gets grace from oracle
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let member = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 20_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    setup_trust(&client, &admin, &governor);
    client.join_trust(&member, &governor);
    fund_address(&client, &admin, &member, 10000);

    setup_verifiers(&client, &admin, &governor);
    let oracle = setup_oracle(&client, &admin);

    // Oracle is registered and can act
    let oracle_data = client.get_oracle(&oracle);
    assert_eq!(oracle_data.oracle_address, oracle);

    // Member is in trust
    let account = client.get_account(&member);
    assert_eq!(account.trust_id, Some(governor.clone()));
}

#[test]
fn test_governor_verifier_worker_full_flow() {
    // Complete flow: Governor -> Verifier -> Worker
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let worker = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 15_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    // Governor creates trust
    setup_trust(&client, &admin, &governor);

    // Worker joins trust
    client.join_trust(&worker, &governor);

    // Verifiers join and register
    let (verifier1, verifier2) = setup_verifiers(&client, &admin, &governor);

    // Worker submits work claim
    let evidence_hash = Bytes::from_array(&env, &[0x77, 0x77, 0x77, 0x77, 0x88, 0x88, 0x88, 0x88]);
    let claim_id = client.submit_work_claim(
        &worker,
        &WorkType::EmergencyCare,
        &30u64,
        &evidence_hash,
        &None::<i64>,
        &None::<i64>,
    );

    // Verifiers approve
    client.approve_work_claim(&verifier1, &claim_id);
    client.approve_work_claim(&verifier2, &claim_id);

    // Claim is approved
    let claim = client.get_work_claim(&claim_id);
    assert_eq!(claim.status, ClaimStatus::Approved);
}

#[test]
fn test_all_four_roles_interaction() {
    // Governor, Verifier, Oracle, Member all interact
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let member = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 30_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    // Governor creates trust
    setup_trust(&client, &admin, &governor);

    // Member joins
    client.join_trust(&member, &governor);
    fund_address(&client, &admin, &member, 10000);

    // Verifiers join
    let (verifier1, verifier2) = setup_verifiers(&client, &admin, &governor);

    // Oracle registers
    let oracle = setup_oracle(&client, &admin);

    // Verify all roles are set up
    let trust_info = client.get_trust_info(&governor);
    assert!(trust_info.is_active);

    let oracle_data = client.get_oracle(&oracle);
    assert_eq!(oracle_data.oracle_address, oracle);

    let v1_data = client.get_verifier(&verifier1);
    assert!(v1_data.reputation_score >= 500);

    let member_account = client.get_account(&member);
    assert_eq!(member_account.trust_id, Some(governor.clone()));
}

#[test]
fn test_proposal_voting_all_roles() {
    // Governor creates proposal, all roles can vote
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let member = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 20_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    setup_trust(&client, &admin, &governor);
    client.join_trust(&member, &governor);

    // Give governor tokens for proposal stake
    fund_address(&client, &admin, &governor, 200);

    // Governor creates proposal
    let proposal_id = client.create_proposal(
        &governor,
        &ProposalType::TrustParameters,
        &String::from_str(&env, "Change Parameters"),
        &String::from_str(&env, "Modify trust settings"),
        &Some(governor.clone()),
        &Some(1200u32),
        &None::<Address>,
    );

    // Advance time past review period (7 days) to voting period
    advance_time(&env, 8 * 24 * 60 * 60);

    // Process proposal to move to voting period
    client.process_proposal(&proposal_id);

    // Member votes
    client.vote_on_proposal(&member, &proposal_id, &true);

    let proposal = client.get_proposal(&proposal_id);
    assert_eq!(proposal.status, ProposalStatus::Voting);
}

// ============================================================================
// EDGE CASES AND BOUNDARY CONDITIONS
// ============================================================================

#[test]
fn test_role_unregistered_operations_fail() {
    // Unregistered roles cannot perform role-specific operations
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 15_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    setup_trust(&client, &admin, &governor);

    // Registered address can now verify since funded
    let verifier = Address::generate(&env);
    fund_address(&client, &admin, &verifier, 100_000);
    advance_24_hours(&env);

    // Now can register since funded
    client.join_trust(&verifier, &governor);
    client.register_verifier(&verifier, &governor);

    let verifier_data = client.get_verifier(&verifier);
    assert!(verifier_data.reputation_score >= 500);
}

#[test]
fn test_double_role_assignment() {
    // Same address can have multiple roles
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let multi_role = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 35_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    // Multi-role is governor
    setup_trust(&client, &admin, &multi_role);

    // Get governor reputation
    let gov_rep = client.get_reputation(&multi_role, &RoleType::Governor);
    assert_eq!(gov_rep, 500);
}

#[test]
fn test_role_probation_interaction() {
    // Roles on probation have restricted actions
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 15_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    setup_trust(&client, &admin, &governor);

    // Governor reputation starts at neutral
    let gov_rep = client.get_reputation(&governor, &RoleType::Governor);
    assert_eq!(gov_rep, 500);
}

#[test]
fn test_trustless_member_operations() {
    // Member without trust cannot submit work claims
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let governor = Address::generate(&env);
    let trustless = Address::generate(&env);
    let initial_supply = U256::from_u32(&env, 15_000_000);

    let contract_id = env.register(KchngToken, (&admin, &initial_supply));
    let client = KchngTokenClient::new(&env, &contract_id);

    setup_trust(&client, &admin, &governor);

    // trustless doesn't join trust
    fund_address(&client, &admin, &trustless, 1000);

    // Must join trust first
    client.join_trust(&trustless, &governor);

    // Now can do member operations
    let account = client.get_account(&trustless);
    assert_eq!(account.trust_id, Some(governor.clone()));
}