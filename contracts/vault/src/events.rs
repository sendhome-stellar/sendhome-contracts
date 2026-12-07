use soroban_sdk::{contractevent, Address, BytesN, String};

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VaultCreated {
    #[topic]
    pub vault_id: u64,
    #[topic]
    pub sender: Address,
    pub token: Address,
    pub period_secs: u64,
    pub carry_over_cap_periods: u32,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Deposited {
    #[topic]
    pub vault_id: u64,
    #[topic]
    pub sender: Address,
    pub amount: i128,
    pub new_balance: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AllowanceClaimed {
    #[topic]
    pub vault_id: u64,
    #[topic]
    pub beneficiary: Address,
    pub amount: i128,
    pub remaining_accrued: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EarmarkCreated {
    #[topic]
    pub vault_id: u64,
    #[topic]
    pub earmark_id: u64,
    #[topic]
    pub payee: Address,
    pub amount: i128,
    pub label: String,
    pub expires_at: u64,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EarmarkReleased {
    #[topic]
    pub vault_id: u64,
    #[topic]
    pub earmark_id: u64,
    #[topic]
    pub payee: Address,
    pub caller: Address,
    pub amount: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EarmarkReclaimed {
    #[topic]
    pub vault_id: u64,
    #[topic]
    pub earmark_id: u64,
    #[topic]
    pub sender: Address,
    pub amount: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BeneficiaryUpdated {
    #[topic]
    pub vault_id: u64,
    #[topic]
    pub beneficiary: Address,
    pub allowance_per_period: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BeneficiaryRemoved {
    #[topic]
    pub vault_id: u64,
    #[topic]
    pub beneficiary: Address,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VaultPaused {
    #[topic]
    pub vault_id: u64,
    #[topic]
    pub sender: Address,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VaultUnpaused {
    #[topic]
    pub vault_id: u64,
    #[topic]
    pub sender: Address,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RemainingWithdrawn {
    #[topic]
    pub vault_id: u64,
    #[topic]
    pub sender: Address,
    pub amount: i128,
    pub new_balance: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContractUpgraded {
    #[topic]
    pub admin: Address,
    pub new_wasm_hash: BytesN<32>,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CarryOverCapUpdated {
    #[topic]
    pub vault_id: u64,
    #[topic]
    pub sender: Address,
    pub carry_over_cap_periods: u32,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EarmarkExpiryExtended {
    #[topic]
    pub vault_id: u64,
    #[topic]
    pub earmark_id: u64,
    #[topic]
    pub sender: Address,
    pub old_expires_at: u64,
    pub new_expires_at: u64,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VaultClosed {
    #[topic]
    pub vault_id: u64,
    #[topic]
    pub sender: Address,
}
