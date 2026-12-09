# KCHNG v7: one storage entry per record

Branch `d/kchng-v7-storage` (2026-12-09). Not deployed to mainnet.

## Why

v6 keeps each collection (accounts, trusts, verifiers, claims, proposals…) in
one persistent `Map` entry. Every write rewrites the whole collection, so the
fee grows with every member, and a Soroban entry may not pass 64 KiB on
mainnet: a v6 accounts map stops at about 200 accounts (1,000 accounts is
~300 KB and is refused by the network limits in the tests).

## What changed

- `src/pmap.rs`: `PMap<K, V>`, the same API the contract used on `Map`
  (`get`, `set`, `contains_key`, `remove`, `len`, `iter`), stored per record
  with a paged index (64 keys a page). The public interface of the contract
  is unchanged.
- Writes do not prepay rent: a new entry is paid for the network's minimum TTL
  at creation. Extending every touched entry on each write cost ~2.5 XLM of
  rent per join (measured). `PMap::keep_alive` extends a record when needed.
- `migrate_batch(admin, n)` and `migration_pending()`: move v6 maps into
  per-entry storage, one collection per call, `n` = 10 records per call fits a
  mainnet transaction (footprint limit 100 entries).
- Release profile: `opt-level = "z"`, LTO; after `wasm-opt -Oz` the WASM is
  111,827 bytes.
- `Cargo.lock` pins `ed25519-dalek` 2.2: soroban-env-host 25.0.1 asks for
  `>=2.0.0`, which resolves to 3.0 and does not compile.

## Measured

Resource fee of `join_genesis_trust`, pubnet fee schedule, under mainnet
transaction limits (`test_v7::join_fee_does_not_grow_with_members`):

| members before the join | resource fee | write bytes |
|---|---|---|
| 10 | 280,386 stroops (0.0280 XLM) | 2,696 |
| 100 | 285,815 stroops (0.0286 XLM) | 3,736 |
| 1,000 | 303,983 stroops (0.0304 XLM) | 3,896 |

Not counted above: the signer's auth nonce (a temporary entry whose rent
depends on the signature expiry the caller chooses).

Testnet, fresh deploy `CAYFLDNEA4LIJCWCGGLRU7WPGFVS5F74LCALERQQSE2HT33VRG4UYQF2`
from a throwaway key, real transactions, simulated `minResourceFee`:

| members before the join | resource fee |
|---|---|
| 10 | 354,626 stroops (0.0355 XLM) |
| 24 | 355,171 stroops (0.0355 XLM) |

v6 for comparison (simulated 2026-12-07): ~16.6 XLM testnet, ~134 XLM mainnet.

Tests: the 89 v6 tests pass unchanged; 3 new tests (index through removes
across pages, migration of the largest possible v6 accounts map in batches
under mainnet limits, join fee at 10/100/1,000 members).

Not yet measured: `submit_work_claim` (it needs registered verifiers).

## Mainnet state (read 2026-12-09)

Contract `CCGG5P7H…MKX6` holds 1 account, 1 trust (genesis), 0 verifiers and
0 work claims. So the 134 XLM simulated on mainnet cannot come from member
growth; it most likely includes rent for restoring or extending expired
entries. Simulate on mainnet before deciding.

## Upgrade steps (Paul runs these himself)

v6 has no upgrade function, so v7 cannot replace v6's code in place: like
v1–v6, it is a new contract.

1. `cargo build --target wasm32v1-none --release` in `packages/contracts`,
   then `stellar contract optimize --wasm target/wasm32v1-none/release/kchng_contract.wasm`.
2. `stellar contract upload --network mainnet --source <admin> --wasm <optimized.wasm>`.
3. `stellar contract deploy --network mainnet --source <admin> --wasm-hash <hash> -- --creator <admin address> --initial_supply <supply>`.
4. Update `packages/shared/src/networks.ts` here and `KCHNG_MAINNET` in Padawa's `src/lib/kchng/stellar.ts`.
5. Register at least two verifiers in the genesis trust (each stakes
   100,000 KCHNG): until then no work claim can be verified.

Mainnet v6 holds only the admin account and the genesis trust, so nothing
needs migrating beyond what the constructor recreates. `migrate_batch` is for
a v6 contract with members, should one ever be upgraded in place.
