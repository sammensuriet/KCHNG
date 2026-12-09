//! v7 storage: one persistent entry per record (2026-12-09).
//!
//! v6 kept each collection (accounts, trusts, claims…) in ONE persistent
//! entry, a `Map`, so every write rewrote the whole collection and its fee
//! grew with every member (~134 XLM to join on mainnet). `PMap` keeps the same
//! API the contract already uses (`get`, `set`, `contains_key`, `remove`,
//! `len`, `iter`) but stores each record under its own key, with a paged index
//! (64 keys a page) for `len` and `iter`. A write touches the record, its
//! index slot and one page: the cost no longer grows with the collection.
//!
//! Storage keys, for collection prefix `p` (the v6 `KEY_*` value):
//!   (p, 0, k)    record
//!   (p, 1, k)    position in the index
//!   (p, 2, page) up to 64 keys
//!   (p, 3)       count
use core::marker::PhantomData;
use soroban_sdk::{Env, IntoVal, TryFromVal, Val, Vec};

const PAGE: u32 = 64;
const REC: u32 = 0;
const POS: u32 = 1;
const PAGES: u32 = 2;
const COUNT: u32 = 3;
/// Extend a written entry when it has under ~30 days left, to ~180 days (5 s ledgers).
pub const TTL_THRESHOLD: u32 = 518_400;
pub const TTL_EXTEND_TO: u32 = 3_110_400;

pub struct PMap<K, V> {
    env: Env,
    p: u32,
    _kv: PhantomData<(K, V)>,
}

/// Whether a collection holds anything (v6: `persistent().has(&KEY_*)`).
pub fn pmap_exists(env: &Env, p: u32) -> bool {
    env.storage().persistent().get::<_, u32>(&(p, COUNT)).unwrap_or(0) > 0
}

impl<K, V> PMap<K, V>
where
    K: IntoVal<Env, Val> + TryFromVal<Env, Val> + Clone,
    V: IntoVal<Env, Val> + TryFromVal<Env, Val>,
    Val: TryFromVal<Env, K> + TryFromVal<Env, V>,
{
    pub fn load(env: &Env, p: u32) -> Self {
        PMap { env: env.clone(), p, _kv: PhantomData }
    }

    /// Rent: a new entry is paid for the network's minimum TTL when it is
    /// created. Extending every touched entry on each write made a join cost
    /// ~2.5 XLM of prepaid rent (measured 2026-12-09), so writes do not extend;
    /// `keep_alive` lets anyone extend a record on its own (an off-chain job).
    fn bump<Key: IntoVal<Env, Val>>(&self, _key: &Key) {}

    /// Extend one record and its index entries to ~180 days (anyone may pay for this).
    pub fn keep_alive(&self, k: K) {
        let s = self.env.storage().persistent();
        for key in [(self.p, REC, k.clone()), (self.p, POS, k)] {
            if s.has(&key) {
                s.extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND_TO);
            }
        }
    }

    pub fn len(&self) -> u32 {
        self.env.storage().persistent().get::<_, u32>(&(self.p, COUNT)).unwrap_or(0)
    }

    pub fn get(&self, k: K) -> Option<V> {
        self.env.storage().persistent().get(&(self.p, REC, k))
    }

    pub fn contains_key(&self, k: K) -> bool {
        self.env.storage().persistent().has(&(self.p, REC, k))
    }

    fn page(&self, n: u32) -> Vec<K> {
        self.env.storage().persistent().get(&(self.p, PAGES, n)).unwrap_or(Vec::new(&self.env))
    }

    fn put_page(&self, n: u32, v: &Vec<K>) {
        let key = (self.p, PAGES, n);
        if v.is_empty() {
            self.env.storage().persistent().remove(&key);
        } else {
            self.env.storage().persistent().set(&key, v);
            self.bump(&key);
        }
    }

    fn set_count(&self, n: u32) {
        let key = (self.p, COUNT);
        self.env.storage().persistent().set(&key, &n);
        self.bump(&key);
    }

    pub fn set(&mut self, k: K, v: V) {
        let rec = (self.p, REC, k.clone());
        if !self.env.storage().persistent().has(&rec) {
            let n = self.len();
            let mut page = self.page(n / PAGE);
            page.push_back(k.clone());
            self.put_page(n / PAGE, &page);
            let pos = (self.p, POS, k);
            self.env.storage().persistent().set(&pos, &n);
            self.bump(&pos);
            self.set_count(n + 1);
        } else {
            self.bump(&(self.p, POS, k));
        }
        self.env.storage().persistent().set(&rec, &v);
        self.bump(&rec);
    }

    pub fn remove(&mut self, k: K) -> Option<V> {
        let rec = (self.p, REC, k.clone());
        let old: Option<V> = self.env.storage().persistent().get(&rec);
        old.as_ref()?;
        let pos_key = (self.p, POS, k);
        let at: u32 = self.env.storage().persistent().get(&pos_key).unwrap();
        let last = self.len() - 1;
        let mut last_page = self.page(last / PAGE);
        let moved = last_page.pop_back().unwrap();
        if at != last {
            // Swap the last key into the freed slot.
            if at / PAGE == last / PAGE {
                last_page.set(at % PAGE, moved.clone());
            } else {
                let mut page = self.page(at / PAGE);
                page.set(at % PAGE, moved.clone());
                self.put_page(at / PAGE, &page);
            }
            let moved_pos = (self.p, POS, moved);
            self.env.storage().persistent().set(&moved_pos, &at);
            self.bump(&moved_pos);
        }
        self.put_page(last / PAGE, &last_page);
        self.env.storage().persistent().remove(&pos_key);
        self.env.storage().persistent().remove(&rec);
        self.set_count(last);
        old
    }

    pub fn iter(&self) -> PIter<K, V> {
        PIter { map: PMap::load(&self.env, self.p), at: 0, len: self.len(), page_no: u32::MAX, page: Vec::new(&self.env) }
    }
}

pub struct PIter<K, V> {
    map: PMap<K, V>,
    at: u32,
    len: u32,
    page_no: u32,
    page: Vec<K>,
}

impl<K, V> Iterator for PIter<K, V>
where
    K: IntoVal<Env, Val> + TryFromVal<Env, Val> + Clone,
    V: IntoVal<Env, Val> + TryFromVal<Env, Val>,
    Val: TryFromVal<Env, K> + TryFromVal<Env, V>,
{
    type Item = (K, V);
    fn next(&mut self) -> Option<(K, V)> {
        while self.at < self.len {
            let n = self.at / PAGE;
            if n != self.page_no {
                self.page = self.map.page(n);
                self.page_no = n;
            }
            let k = self.page.get(self.at % PAGE)?;
            self.at += 1;
            if let Some(v) = self.map.get(k.clone()) {
                return Some((k, v));
            }
        }
        None
    }
}

/// v6 → v7: copy up to `n` records of the v6 `Map` stored at `p` (u32 key)
/// into per-entry storage. Returns how many v6 records are left; at 0 the v6
/// entry is removed. Safe to call again: records already copied are skipped.
pub fn migrate_legacy<K, V>(env: &Env, p: u32, n: u32) -> u32
where
    K: IntoVal<Env, Val> + TryFromVal<Env, Val> + Clone,
    V: IntoVal<Env, Val> + TryFromVal<Env, Val> + Clone,
    Val: TryFromVal<Env, K> + TryFromVal<Env, V>,
{
    let legacy: Option<soroban_sdk::Map<K, V>> = env.storage().persistent().get(&p);
    let Some(mut legacy) = legacy else { return 0 };
    let mut map: PMap<K, V> = PMap::load(env, p);
    let mut done = 0u32;
    while done < n {
        let Some((k, v)) = legacy.iter().next() else { break };
        legacy.remove(k.clone());
        if !map.contains_key(k.clone()) {
            map.set(k, v);
        }
        done += 1;
    }
    let left = legacy.len();
    if left == 0 {
        env.storage().persistent().remove(&p);
    } else {
        env.storage().persistent().set(&p, &legacy);
    }
    left
}

/// Whether any v6 collection still waits for `migrate_batch`.
pub fn legacy_pending(env: &Env, keys: &[u32]) -> bool {
    keys.iter().any(|k| env.storage().persistent().has(k))
}
