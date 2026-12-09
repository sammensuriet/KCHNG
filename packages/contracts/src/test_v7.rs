//! v7 per-entry storage: behaviour, migration from v6, and cost that does not
//! grow with members (2026-12-09).
extern crate std;
use std::println;

use soroban_sdk::testutils::Address as _;
use soroban_sdk::testutils::cost_estimate::NetworkInvocationResourceLimits;
use soroban_sdk::{Address, Env, Map, U256};

use crate::pmap::PMap;
use crate::{AccountData, KchngToken, KchngTokenClient};

const KEY_ACCOUNTS: u32 = 100;
/// Records per migrate_batch call that fit in one mainnet transaction.
const BATCH: u32 = 10;
/// Accounts in the v6 fixture (see the test).
const LEGACY: usize = 200;

fn setup(env: &Env) -> (Address, KchngTokenClient<'_>) {
    env.mock_all_auths();
    let admin = Address::generate(env);
    let id = env.register(KchngToken, (&admin, &U256::from_u32(env, 1_000_000)));
    (admin, KchngTokenClient::new(env, &id))
}

#[test]
fn pmap_keeps_index_through_removes_across_pages() {
    let env = Env::default();
    let (_, client) = setup(&env);
    env.cost_estimate().disable_resource_limits(); // 200 writes in one go is a fixture, not a transaction
    env.cost_estimate().budget().reset_unlimited();
    env.as_contract(&client.address, || {
        let mut m: PMap<u64, u64> = PMap::load(&env, 4242);
        for i in 0..200u64 {
            m.set(i, i * 10);
        }
        assert_eq!(m.len(), 200);
        m.set(5, 55); // update, not a new entry
        assert_eq!(m.len(), 200);
        for i in (0..200u64).step_by(3) {
            assert!(m.remove(i).is_some());
        }
        assert!(m.remove(0).is_none());
        assert_eq!(m.len(), 133);
        let mut seen = 0u32;
        let mut sum = 0u64;
        for (k, v) in m.iter() {
            assert!(k % 3 != 0);
            assert_eq!(v, if k == 5 { 55 } else { k * 10 });
            seen += 1;
            sum += k;
        }
        assert_eq!(seen, 133);
        assert_eq!(sum, (0..200u64).filter(|k| k % 3 != 0).sum::<u64>());
        assert_eq!(m.get(7), Some(70));
        assert!(!m.contains_key(9));
    });
}

#[test]
fn migrates_the_largest_v6_account_map_in_batches() {
    let env = Env::default();
    let (admin, client) = setup(&env);
    env.cost_estimate().disable_resource_limits(); // writing the v6 fixture
    env.cost_estimate().budget().reset_unlimited();
    // A v6 Map entry may not pass 64 KiB on mainnet: about 200 accounts is the most
    // a v6 contract can ever hold (1,000 accounts is ~300 KB and is refused).
    let people: std::vec::Vec<Address> = (0..LEGACY).map(|_| Address::generate(&env)).collect();
    env.as_contract(&client.address, || {
        // The v6 layout: every account in one Map under KEY_ACCOUNTS.
        let mut legacy: Map<Address, AccountData> = Map::new(&env);
        for (i, a) in people.iter().enumerate() {
            legacy.set(
                a.clone(),
                AccountData { balance: U256::from_u32(&env, i as u32), last_activity: u64::MAX, grace_period_end: 0, trust_id: None, contribution_hours: 0, grace_periods_used: 0, last_grace_year: 0 },
            );
        }
        env.storage().persistent().set(&KEY_ACCOUNTS, &legacy);
    });
    // Real network limits from here: each batch must fit in one transaction.
    env.cost_estimate().enforce_resource_limits(<soroban_env_host::InvocationResourceLimits as NetworkInvocationResourceLimits>::mainnet());
    assert!(client.migration_pending());
    let mut rounds = 0;
    loop {
        env.cost_estimate().budget().reset_unlimited();
        rounds += 1;
        if client.migrate_batch(&admin, &BATCH) == 0 {
            break;
        }
    }
    assert_eq!(rounds, LEGACY.div_ceil(BATCH as usize));
    assert!(!client.migration_pending());
    for i in [0usize, 1, 99, LEGACY - 2, LEGACY - 1] {
        assert_eq!(client.get_account(&people[i]).balance, U256::from_u32(&env, i as u32));
    }
    assert_eq!(client.migrate_batch(&admin, &BATCH), 0); // idempotent
}

/// Resource fee (pubnet fee schedule) of join_genesis_trust at 10, 100 and
/// 1,000 members, under mainnet transaction limits. The members are written
/// straight into per-entry storage (1,000 real joins take minutes in a debug
/// build); the measured join is a real call. Prints the table for the PR.
#[test]
fn join_fee_does_not_grow_with_members() {
    let mut rows = std::vec::Vec::new();
    for members in [10u32, 100, 1000] {
        let env = Env::default();
        let (_, client) = setup(&env);
        env.cost_estimate().disable_resource_limits();
        env.cost_estimate().budget().reset_unlimited();
        let genesis: Address = client.get_genesis_trust_id();
        env.cost_estimate().budget().reset_unlimited();
        env.as_contract(&client.address, || {
            let mut accounts: PMap<Address, AccountData> = PMap::load(&env, KEY_ACCOUNTS);
            for _ in 0..members {
                accounts.set(
                    Address::generate(&env),
                    AccountData { balance: U256::from_u32(&env, 0), last_activity: u64::MAX, grace_period_end: 0, trust_id: Some(genesis.clone()), contribution_hours: 0, grace_periods_used: 0, last_grace_year: 0 },
                );
            }
        });
        env.cost_estimate().enforce_resource_limits(<soroban_env_host::InvocationResourceLimits as NetworkInvocationResourceLimits>::mainnet());
        env.cost_estimate().budget().reset_default();
        client.join_genesis_trust(&Address::generate(&env));
        let fee = env.cost_estimate().fee();
        let res = env.cost_estimate().resources();
        // The temporary entry is the member's signature nonce: its rent depends on the
        // expiry the signer picks (the test's mock auth picks a long one), not on v7.
        rows.push((members, fee.total - fee.temporary_entry_rent, fee.temporary_entry_rent, res.write_bytes));
    }
    println!("members | join resource fee | + signature nonce rent (test auth) | write bytes");
    for (m, f, t, w) in &rows {
        println!("{m} | {f} stroops ({:.4} XLM) | {t} stroops | {w}", *f as f64 / 1e7);
    }
    let (first, last) = (rows[0].1, rows[2].1);
    assert!(last <= first + first / 10, "join fee grew from {first} to {last} stroops");
    assert!(last < 500_000, "join fee {last} stroops is over 0.05 XLM");
}
