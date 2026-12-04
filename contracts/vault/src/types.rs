use soroban_sdk::{contracttype, Address, String, Vec};

/// Persistent and instance storage keys for `SendHomeVault`.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DataKey {
    Admin,
    NextVaultId,
    Vault(u64),
    Beneficiary(u64, Address),
    Earmark(u64, u64),
    SenderVaults(Address),
    BeneficiaryVaults(Address),
}

/// Lifecycle state of an earmarked payment.
#[contracttype]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum EarmarkStatus {
    Active = 0,
    Released = 1,
    Reclaimed = 2,
}

/// Core configuration and accounting state for a family remittance vault.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VaultInfo {
    pub id: u64,
    pub sender: Address,
    pub token: Address,
    pub period_secs: u64,
    /// Maximum number of periods of unclaimed allowance that can carry over.
    /// A value of `0` means carry-over is uncapped.
    pub carry_over_cap_periods: u32,
    pub balance: i128,
    pub earmarked_balance: i128,
    pub paused: bool,
    pub created_at: u64,
    pub next_earmark_id: u64,
    pub beneficiary_list: Vec<Address>,
}

/// Per-beneficiary allowance schedule and settlement state.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BeneficiaryInfo {
    pub address: Address,
    pub allowance_per_period: i128,
    pub last_settled_at: u64,
    pub accrued_unclaimed: i128,
    pub total_claimed: i128,
}

/// Earmarked funds reserved for an approved payee (e.g., school, clinic, landlord).
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EarmarkInfo {
    pub id: u64,
    pub vault_id: u64,
    pub payee: Address,
    pub amount: i128,
    pub label: String,
    pub expires_at: u64,
    pub status: EarmarkStatus,
}
