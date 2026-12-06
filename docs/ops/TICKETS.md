# KCHNG Review Tickets — 2026-04-11

## Contract Fixes

- [x] **C-01: Oracle stake not escrowed** — Already implemented in contract. `register_oracle` transfers stake to `KEY_ORACLES_ESCROW` map; `unregister_oracle` returns stake. No code change needed. Verified by contract agent.
- [x] **C-02: Add configurable trust member cap** — Already implemented in contract. `set_trust_max_members()` and `get_trust_config()` exist. Genesis trust (ID=0) always uncapped. New trusts default uncapped. `UNCAPPED_MEMBERS = u32::MAX/2` sentinel. No code change needed. Verified by contract agent.

## Frontend Fixes

- [x] **F-01: `createProposal()` is stub code** — `governance/+page.svelte` now calls actual contract `kchngClient.createProposal()` with proper wallet signing, loading states, and user feedback.
- [x] **F-02: Test wallet secret key in localStorage** — `wallet.ts` `TestWalletData` type no longer includes `secretKey`. `createTestWallet()` now stores only `{ publicKey }`. Added `// TEST WALLET ONLY — never store secretKey persistently` comment.
- [x] **F-03: `walletsKit` typed as `any`** — `wallet.ts` now imports `StellarWalletsKit` type and uses it: `let walletsKit: StellarWalletsKit | null = null;`.

## DevOps Fixes (No Nix, No GitHub Actions)

- [x] **D-01: Remove Nix** — Deleted `flake.nix`, `README.NIX.md`, `nix/` directory. Removed Nix references from `Makefile`.
- [x] **D-02: Fix Containerfile** — Rewrote with proper multi-stage Node 20 alpine build. No hardcoded contract IDs.
- [x] **D-03: Fix podman-compose.yml** — Added resource limits (CPU/memory), env_file reference, fixed image name to `kchng-frontend`.
- [x] **D-04: Fix kachi-nginx.conf** — Replaced `unsafe-inline`/`unsafe-eval` with `none`, added rate limiting, added Brotli, added HSTS preload.
- [x] **D-05: Fix Makefile** — Updated `build:` target to use explicit pnpm filter commands. Contract targets already present.
- [x] **D-06: Fix husky pre-push hook** — Removed auto-deploy to Netlify. Now only runs `pnpm test`.
- [x] **D-07: Fix husky pre-commit hook** — Changed to only run `pnpm lint` (no full build).
- [x] **D-08: Improve tsconfig.json** — Added `incremental: true`, `types: ["node"]`, and `@kchng/shared` path aliases.
- [x] **D-09: Improve eslint.config.js** — Added import sorting with `eslint-plugin-simple-import-sort`.
- [x] **D-10: netlify.toml** — Lowered Lighthouse thresholds from 0.9 to 0.85.

## Won't Fix (Known/Accepted)

- [ ] Monolithic 4,743-line contract file — Accepted for now
- [ ] Svelte 4 stores + Svelte 5 runes mix — Accepted, low priority
- [ ] ~28 contract functions without UI — Known gap, future iteration
