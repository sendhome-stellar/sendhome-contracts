use soroban_sdk::contracterror;

/// Typed errors returned by `SendHomeVault` entrypoints.
#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum VaultError {
    VaultNotFound = 1,
    Unauthorized = 2,
    VaultPaused = 3,
    InvalidAmount = 4,
    InvalidPeriod = 5,
    InsufficientBalance = 6,
    BeneficiaryNotFound = 7,
    NothingToClaim = 8,
    EarmarkNotFound = 9,
    EarmarkNotActive = 10,
    EarmarkNotExpired = 11,
    EarmarkExpired = 12,
    InvalidExpiry = 13,
    DuplicateBeneficiary = 14,
    Overflow = 15,
    EmptyLabel = 16,
    AlreadyInitialized = 17,
    NotInitialized = 18,
    TooManyBeneficiaries = 19,
    VaultNotEmpty = 20,
}
