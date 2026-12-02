<!--
Suggested GitHub Description: Cross-border family remittance vaults with scheduled allowances and payee earmarks on Stellar Soroban.
Suggested GitHub Topics: stellar, soroban, smart-contracts, rust, remittances, usdc, defi, sep-24
-->

# SendHome Contracts

**Programmable family remittance vaults with scheduled allowances and payee earmarks on Stellar Soroban.**

Sending money home (e.g., US/UK to Nigeria, Ghana, or Kenya) costs 5–10% in fees, takes days to settle, and leaves the sender with zero visibility or control over how funds are spent. By combining Stellar's anchor network (SEP-10/SEP-24/SEP-38) with a Soroban smart contract vault, USDC settles in seconds for fractions of a cent while senders schedule recurring household allowances (with configurable carry-over caps) and earmark funds for approved payees such as schools, clinics, or landlords.

## Why Stellar & Soroban

- **Sub-5-second finality & tiny fees:** Soroban transactions cost fractions of a cent, making small weekly or daily family allowances economically viable.
- **Native Stellar Asset Contract (SAC):** `SendHomeVault` moves USDC, SRT, or XLM directly via the standard `soroban_sdk::token::Client` without custom wrapped-token bookkeeping.
- **Anchor ecosystem:** Stellar's SEP-1, SEP-10, SEP-24, and SEP-38 standards plug local NGN, GHS, and KES cash-in/cash-out rails directly into the vault.

## Architecture

```mermaid
flowchart LR
  Sender["Sender Wallet"] -->|"deposit (SAC token)"| Vault["SendHomeVault (Soroban)"]
  Vault -->|"claim_allowance"| Beneficiary["Beneficiary Wallet"]
  Vault -->|"release_earmark"| Payee["Approved Payee (School / Clinic)"]
  Vault -->|"reclaim_earmark (after expiry)"| Vault
  Vault -->|"Contract Events"| Indexer["sendhome-api Event Indexer"]
```

## Quickstart

```bash
git clone https://github.com/sendhome-stellar/sendhome-contracts.git && cd sendhome-contracts
make test
make lint
make build
make deploy-testnet
```

## Testnet Deployment

| Contract | Network | Contract ID |
| --- | --- | --- |
| `sendhome_vault` | Stellar Testnet | `CCOXYGS7J4EGZOOFHLXLPSA55BIJPO2QXDR7RUOZ4WCPED73DB3RLJPV` |

- Deployment metadata: [`deployments/testnet.json`](./deployments/testnet.json)
- Explorer: <https://lab.stellar.org/r/testnet/contract/CCOXYGS7J4EGZOOFHLXLPSA55BIJPO2QXDR7RUOZ4WCPED73DB3RLJPV>

## Screenshots

- _Placeholder:_ `docs/screenshots/vault-events-explorer.png` — Soroban contract events on Stellar Expert Testnet.

## Roadmap

- Multi-asset vaults and per-beneficiary custom period overrides
- Partial earmark milestone releases for multi-term school tuition
- Guardian co-signing for large `withdraw_remaining` calls
- Mainnet security audit and formal invariant fuzzing
