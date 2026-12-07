<!--
Suggested GitHub Description: Cross-border family remittance vaults with scheduled allowances and payee earmarks on Stellar Soroban.
Suggested GitHub Topics: stellar, soroban, smart-contracts, rust, remittances, usdc, defi, sep-24
-->

# SendHome Contracts

**Programmable family remittance vaults with scheduled allowances and payee earmarks on Stellar Soroban.**

Sending money home (for example, US/UK to Nigeria, Ghana, or Kenya) typically costs **5–10% in fees and FX spread**, takes **2–5 business days**, and gives the sender zero control over how funds are used. **SendHome** pairs Stellar's anchor network (SEP-10/SEP-24/SEP-38) with a Soroban smart contract vault (`SendHomeVault`) so USDC settles in seconds for fractions of a cent while senders schedule recurring household allowances and lock earmarked funds for approved payees (schools, clinics, landlords).

---

## Table of Contents

- [Why Stellar & Soroban](#why-stellar--soroban)
- [Architecture](#architecture)
- [Quickstart](#quickstart)
- [Testnet Deployment](#testnet-deployment)
- [Contract Interface Reference](#contract-interface-reference)
  - [Write Entrypoints](#write-entrypoints)
  - [Read-Only Views](#read-only-views)
  - [Storage Layout & TTL Policy](#storage-layout--ttl-policy)
  - [Allowance & Carry-Over Math](#allowance--carry-over-math)
  - [Contract Events](#contract-events)
  - [Typed Errors (`VaultError`)](#typed-errors-vaulterror)
- [Security & Testing](#security--testing)
- [Makefile Targets](#makefile-targets)
- [Screenshots](#screenshots)
- [Related Repositories](#related-repositories)
- [Roadmap](#roadmap)

---

## Why Stellar & Soroban

- **Sub-5-second finality & tiny fees:** Soroban transactions cost fractions of a cent, making frequent weekly or daily household allowances economically viable.
- **Native Stellar Asset Contract (SAC):** `SendHomeVault` moves USDC, SRT, or XLM directly through `soroban_sdk::token::Client` without custom wrapped-token accounting.
- **Anchor interoperability:** Stellar's SEP-1, SEP-10, SEP-24, and SEP-38 standards plug local NGN, GHS, and KES cash-in/cash-out rails directly into the vault lifecycle.

---

## Architecture

```mermaid
flowchart LR
  Sender["Sender Wallet"] -->|"deposit (SAC token)"| Vault["SendHomeVault (Soroban)"]
  Vault -->|"claim_allowance (elapsed periods + cap)"| Beneficiary["Beneficiary Wallet"]
  Vault -->|"release_earmark (strictly to payee)"| Payee["Approved Payee (School / Clinic / Landlord)"]
  Vault -->|"reclaim_earmark (after expires_at)"| Vault
  Vault -->|"Contract Events"| Indexer["sendhome-api Event Indexer"]
```

---

## Quickstart

```bash
git clone https://github.com/sendhome-stellar/sendhome-contracts.git && cd sendhome-contracts
make test
make lint
make build
make deploy-testnet
```

---

## Testnet Deployment

| Contract | Network | Contract ID |
| --- | --- | --- |
| `sendhome_vault` | Stellar Testnet | `CCOXYGS7J4EGZOOFHLXLPSA55BIJPO2QXDR7RUOZ4WCPED73DB3RLJPV` |

- **Deployment manifest:** [`deployments/testnet.json`](./deployments/testnet.json)
- **Deployer account:** `GDC5RYRCLPU7RSNNXXHXNUQAYEU4QLZVKTWHUOXCJAA2L7KIK5ZSELXV`
- **Explorer:** <https://lab.stellar.org/r/testnet/contract/CCOXYGS7J4EGZOOFHLXLPSA55BIJPO2QXDR7RUOZ4WCPED73DB3RLJPV>

---

## Contract Interface Reference

### Write Entrypoints

| Function | Authorized Caller | Description |
| --- | --- | --- |
| `initialize(admin)` | `admin` | Initializes the contract admin for upgrade governance (one-time only). |
| `upgrade(new_wasm_hash)` | `admin` | Upgrades the contract WASM in place. |
| `create_vault(sender, token, beneficiaries, period_secs, carry_over_cap_periods)` | `sender` | Creates a new vault with initial `(Address, i128)` beneficiaries (max `25`) and schedule; returns `u64` `vault_id`. |
| `deposit(vault_id, sender, amount)` | `sender` | Transfers `amount` of the vault's SAC token from `sender` into the contract; returns new balance. |
| `claim_allowance(vault_id, beneficiary)` | `beneficiary` | Settles elapsed periods up to `carry_over_cap_periods` and transfers claimable tokens (bounded by `balance - earmarked_balance`). |
| `create_earmark(vault_id, sender, payee, amount, label, expires_at)` | `sender` | Reserves `amount` from un-earmarked balance for `payee` until `expires_at`; returns `u64` `earmark_id`. |
| `create_earmarks(vault_id, sender, items)` | `sender` | Atomically creates multiple `(payee, amount, label, expires_at)` earmarks in one transaction; returns `Vec<u64>`. |
| `extend_earmark_expiry(vault_id, earmark_id, sender, new_expires_at)` | `sender` | Extends the `expires_at` deadline of an active earmark. |
| `release_earmark(vault_id, earmark_id, caller)` | `sender` OR active `beneficiary` | Releases an active, non-expired earmark strictly to `earmark.payee`. |
| `reclaim_earmark(vault_id, earmark_id, sender)` | `sender` | Reclaims an expired (`now >= expires_at`) active earmark back into the vault's available balance. |
| `update_beneficiary(vault_id, sender, beneficiary, allowance_per_period)` | `sender` | Adds a new beneficiary (up to `MAX_BENEFICIARIES = 25`) or settles and updates an existing beneficiary's allowance. |
| `remove_beneficiary(vault_id, sender, beneficiary)` | `sender` | Removes a beneficiary from the vault and updates `BeneficiaryVaults` index. |
| `set_carry_over_cap(vault_id, sender, new_cap_periods)` | `sender` | Updates `carry_over_cap_periods` (`0` = uncapped) for future allowance settlements. |
| `pause(vault_id, sender)` / `unpause(vault_id, sender)` | `sender` | Pauses or resumes deposits, claims, earmark creation, and earmark releases. |
| `withdraw_remaining(vault_id, sender, amount)` | `sender` | Withdraws up to `balance - earmarked_balance` back to `sender`. |
| `close_vault(vault_id, sender)` | `sender` | Closes an empty vault (`balance == 0` and `earmarked_balance == 0`) and cleans up storage. |

### Read-Only Views

- `get_admin() -> Address`
- `get_vault(vault_id) -> VaultInfo`
- `get_available_balance(vault_id) -> i128`
- `get_beneficiary(vault_id, beneficiary) -> BeneficiaryInfo`
- `get_beneficiaries(vault_id) -> Vec<BeneficiaryInfo>`
- `get_beneficiaries_page(vault_id, offset, limit) -> Vec<BeneficiaryInfo>`
- `get_claimable_allowance(vault_id, beneficiary) -> i128`
- `get_earmark(vault_id, earmark_id) -> EarmarkInfo`
- `get_earmarks(vault_id) -> Vec<EarmarkInfo>`
- `get_earmarks_page(vault_id, offset, limit) -> Vec<EarmarkInfo>`
- `get_sender_vaults(sender) -> Vec<u64>`
- `get_beneficiary_vaults(beneficiary) -> Vec<u64>`

### Storage Layout & TTL Policy

| Key (`DataKey`) | Tier | Value |
| --- | --- | --- |
| `Admin` | Instance | `Address` (upgrade admin) |
| `NextVaultId` | Instance | `u64` monotonic counter |
| `Vault(vault_id)` | Persistent | `VaultInfo` |
| `Beneficiary(vault_id, Address)` | Persistent | `BeneficiaryInfo` |
| `Earmark(vault_id, earmark_id)` | Persistent | `EarmarkInfo` |
| `SenderVaults(Address)` | Persistent | `Vec<u64>` |
| `BeneficiaryVaults(Address)` | Persistent | `Vec<u64>` |

All reads and writes extend TTLs (`threshold = 17,280` ledgers / ~1 day, `bump = 518,400` ledgers / ~30 days).

### Allowance & Carry-Over Math

- Elapsed periods are computed as `(now - last_settled_at) / period_secs` using checked arithmetic.
- If `carry_over_cap_periods == 0`, unclaimed periods carry over uncapped.
- If `carry_over_cap_periods > 0`, total accrued unclaimed allowance is capped at `allowance_per_period * carry_over_cap_periods`.
- If the vault's available balance (`balance - earmarked_balance`) is less than `total_accrued`, the beneficiary receives `available` and the remainder stays in `accrued_unclaimed` until the sender tops up.

### Contract Events

Every state-changing call emits a typed `#[contractevent]`:
`VaultCreated`, `Deposited`, `AllowanceClaimed`, `EarmarkCreated`, `EarmarkReleased`, `EarmarkReclaimed`, `EarmarkExpiryExtended`, `BeneficiaryUpdated`, `BeneficiaryRemoved`, `CarryOverCapUpdated`, `VaultPaused`, `VaultUnpaused`, `RemainingWithdrawn`, `VaultClosed`, `ContractUpgraded`.

### Typed Errors (`VaultError`)

| Code | Variant | Meaning |
| --- | --- | --- |
| `1` | `VaultNotFound` | Vault ID does not exist |
| `2` | `Unauthorized` | Caller lacks role permission |
| `3` | `VaultPaused` | Vault is currently paused |
| `4` | `InvalidAmount` | Amount must be `> 0` |
| `5` | `InvalidPeriod` | `period_secs` must be `> 0` |
| `6` | `InsufficientBalance` | Insufficient un-earmarked balance |
| `7` | `BeneficiaryNotFound` | Address is not an active beneficiary |
| `8` | `NothingToClaim` | No elapsed allowance accrued |
| `9` | `EarmarkNotFound` | Earmark ID does not exist |
| `10` | `EarmarkNotActive` | Earmark already released or reclaimed |
| `11` | `EarmarkNotExpired` | Cannot reclaim before `expires_at` |
| `12` | `EarmarkExpired` | Cannot release after `expires_at` |
| `13` | `InvalidExpiry` | `expires_at` must be in the future |
| `14` | `DuplicateBeneficiary` | Duplicate address in `create_vault` |
| `15` | `Overflow` | Checked arithmetic overflow |
| `16` | `EmptyLabel` | Earmark label cannot be empty |
| `17` | `AlreadyInitialized` | Contract admin already initialized |
| `18` | `NotInitialized` | Contract admin not initialized |
| `19` | `TooManyBeneficiaries` | Vault exceeds `MAX_BENEFICIARIES` (25) |
| `20` | `VaultNotEmpty` | Cannot close vault with non-zero balance or earmarks |

---

## Security & Testing

- **No `unwrap()` / `panic!`:** All contract logic uses `Result<_, VaultError>` and checked arithmetic (`checked_add`, `checked_sub`, `checked_mul`).
- **Role-based `require_auth()`:** Every state-changing entrypoint authenticates its caller and validates role ownership.
- **Bounded iteration (`MAX_BENEFICIARIES = 25`):** Caps beneficiary list size per vault to prevent Soroban CPU/footprint DoS.
- **Test suite (`contracts/vault/src/test.rs`):** Covers carry-over caps, uncapped partial payouts, earmark release/expiry/reclaim/extension, batch atomic earmarks, vault closure cleanup, paginated views, `MAX_BENEFICIARIES` enforcement, allowance math invariant sweeps, storage TTL extension across ledger advances, unauthenticated call rejection, every `VaultError` variant, and a multi-step family remittance scenario.

---

## Makefile Targets

| Target | Command | Description |
| --- | --- | --- |
| `make build` | `stellar contract build` | Compiles optimized `wasm32v1-none` contract |
| `make test` | `cargo test` | Runs all unit & scenario tests |
| `make fmt` | `cargo fmt --all` | Formats Rust sources |
| `make lint` | `cargo fmt --check` + `cargo clippy --all-targets -- -D warnings` | Enforces formatting and zero Clippy warnings |
| `make deploy-testnet` | `./scripts/deploy-testnet.sh` | Funds deployer via Friendbot, deploys WASM, writes `deployments/testnet.json` |
| `make bindings` | `stellar contract bindings typescript` | Generates TypeScript bindings into `../sendhome-api` and `../sendhome-web` |

---

## Screenshots

- _Placeholder:_ `docs/screenshots/vault-events-explorer.png` — Soroban contract events on Stellar Expert Testnet.

---

## Related Repositories

- **Backend & Indexer:** [`sendhome-stellar/sendhome-api`](https://github.com/sendhome-stellar/sendhome-api)
- **Next.js Frontend:** [`sendhome-stellar/sendhome-web`](https://github.com/sendhome-stellar/sendhome-web)

---

## Roadmap

- Per-beneficiary custom allowance period overrides
- Partial earmark milestone releases for multi-term school tuition
- Optional guardian co-signing for large `withdraw_remaining` calls
- Mainnet security audit and property-based invariant fuzzing
