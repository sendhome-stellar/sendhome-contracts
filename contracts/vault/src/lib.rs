#![no_std]

mod errors;
mod events;
mod math;
mod storage;
mod types;

#[cfg(test)]
mod test;

pub use errors::VaultError;
pub use types::{BeneficiaryInfo, DataKey, EarmarkInfo, EarmarkStatus, VaultInfo};

use soroban_sdk::{contract, contractimpl, token, Address, BytesN, Env, String, Vec};

use events::{
    AllowanceClaimed, BeneficiaryRemoved, BeneficiaryUpdated, CarryOverCapUpdated,
    ContractUpgraded, Deposited, EarmarkCreated, EarmarkExpiryExtended, EarmarkReclaimed,
    EarmarkReleased, RemainingWithdrawn, VaultClosed, VaultCreated, VaultPaused, VaultUnpaused,
};

/// Maximum number of beneficiaries allowed per vault to bound storage and iteration costs.
pub const MAX_BENEFICIARIES: u32 = 25;

#[contract]
pub struct SendHomeVault;

#[contractimpl]
impl SendHomeVault {
    /// Initializes the contract admin for upgrade governance. Can only be called once.
    pub fn initialize(env: Env, admin: Address) -> Result<(), VaultError> {
        if storage::has_admin(&env) {
            return Err(VaultError::AlreadyInitialized);
        }
        admin.require_auth();
        storage::set_admin(&env, &admin);
        Ok(())
    }

    /// Upgrades the contract WASM in place. Restricted to the initialized admin.
    pub fn upgrade(env: Env, new_wasm_hash: BytesN<32>) -> Result<(), VaultError> {
        let admin = storage::get_admin(&env)?;
        admin.require_auth();
        env.deployer()
            .update_current_contract(soroban_sdk::ContractExecutable::Wasm(new_wasm_hash.clone()));
        storage::extend_instance(&env);
        ContractUpgraded {
            admin,
            new_wasm_hash,
        }
        .publish(&env);
        Ok(())
    }

    /// Creates a new remittance vault with initial beneficiaries and allowance schedule.
    /// Set `carry_over_cap_periods` to `0` for uncapped carry-over, or `> 0` to cap
    /// accumulated unclaimed allowances to `allowance_per_period * carry_over_cap_periods`.
    pub fn create_vault(
        env: Env,
        sender: Address,
        token: Address,
        beneficiaries: Vec<(Address, i128)>,
        period_secs: u64,
        carry_over_cap_periods: u32,
    ) -> Result<u64, VaultError> {
        sender.require_auth();

        if period_secs == 0 {
            return Err(VaultError::InvalidPeriod);
        }
        if beneficiaries.len() > MAX_BENEFICIARIES {
            return Err(VaultError::TooManyBeneficiaries);
        }

        let vault_id = storage::allocate_vault_id(&env)?;
        let now = env.ledger().timestamp();
        let mut beneficiary_list = Vec::new(&env);

        for (addr, allowance) in beneficiaries.iter() {
            if allowance <= 0 {
                return Err(VaultError::InvalidAmount);
            }
            if beneficiary_list.contains(&addr) {
                return Err(VaultError::DuplicateBeneficiary);
            }
            beneficiary_list.push_back(addr.clone());

            let info = BeneficiaryInfo {
                address: addr.clone(),
                allowance_per_period: allowance,
                last_settled_at: now,
                accrued_unclaimed: 0,
                total_claimed: 0,
            };
            storage::set_beneficiary(&env, vault_id, &info);
            storage::add_beneficiary_vault(&env, &addr, vault_id);

            BeneficiaryUpdated {
                vault_id,
                beneficiary: addr,
                allowance_per_period: allowance,
            }
            .publish(&env);
        }

        let vault = VaultInfo {
            id: vault_id,
            sender: sender.clone(),
            token: token.clone(),
            period_secs,
            carry_over_cap_periods,
            balance: 0,
            earmarked_balance: 0,
            paused: false,
            created_at: now,
            next_earmark_id: 1,
            beneficiary_list,
        };

        storage::set_vault(&env, &vault);
        storage::add_sender_vault(&env, &sender, vault_id);

        VaultCreated {
            vault_id,
            sender,
            token,
            period_secs,
            carry_over_cap_periods,
        }
        .publish(&env);

        Ok(vault_id)
    }

    /// Deposits `amount` of the vault's Stellar Asset Contract (SAC) token into the vault.
    pub fn deposit(
        env: Env,
        vault_id: u64,
        sender: Address,
        amount: i128,
    ) -> Result<i128, VaultError> {
        sender.require_auth();

        if amount <= 0 {
            return Err(VaultError::InvalidAmount);
        }

        let mut vault = storage::get_vault(&env, vault_id)?;
        if vault.sender != sender {
            return Err(VaultError::Unauthorized);
        }
        if vault.paused {
            return Err(VaultError::VaultPaused);
        }

        let token_client = token::Client::new(&env, &vault.token);
        token_client.transfer(&sender, env.current_contract_address(), &amount);

        vault.balance = vault
            .balance
            .checked_add(amount)
            .ok_or(VaultError::Overflow)?;
        storage::set_vault(&env, &vault);

        Deposited {
            vault_id,
            sender,
            amount,
            new_balance: vault.balance,
        }
        .publish(&env);

        Ok(vault.balance)
    }

    /// Claims up to the beneficiary's accrued allowance for elapsed periods,
    /// bounded by the vault's available (un-earmarked) token balance.
    pub fn claim_allowance(
        env: Env,
        vault_id: u64,
        beneficiary: Address,
    ) -> Result<i128, VaultError> {
        beneficiary.require_auth();

        let mut vault = storage::get_vault(&env, vault_id)?;
        if vault.paused {
            return Err(VaultError::VaultPaused);
        }

        let mut info = storage::get_beneficiary(&env, vault_id, &beneficiary)?;
        let now = env.ledger().timestamp();
        let (total_accrued, new_settled_at) = math::settle_accrued_allowance(
            &info,
            vault.period_secs,
            vault.carry_over_cap_periods,
            now,
        )?;

        if total_accrued <= 0 {
            return Err(VaultError::NothingToClaim);
        }

        let available = math::available_balance(vault.balance, vault.earmarked_balance)?;
        if available <= 0 {
            return Err(VaultError::InsufficientBalance);
        }

        let payout = if total_accrued <= available {
            total_accrued
        } else {
            available
        };

        let remaining_accrued = total_accrued
            .checked_sub(payout)
            .ok_or(VaultError::Overflow)?;

        info.accrued_unclaimed = remaining_accrued;
        info.last_settled_at = new_settled_at;
        info.total_claimed = info
            .total_claimed
            .checked_add(payout)
            .ok_or(VaultError::Overflow)?;

        vault.balance = vault
            .balance
            .checked_sub(payout)
            .ok_or(VaultError::InsufficientBalance)?;

        let token_client = token::Client::new(&env, &vault.token);
        token_client.transfer(&env.current_contract_address(), &beneficiary, &payout);

        storage::set_beneficiary(&env, vault_id, &info);
        storage::set_vault(&env, &vault);

        AllowanceClaimed {
            vault_id,
            beneficiary,
            amount: payout,
            remaining_accrued,
        }
        .publish(&env);

        Ok(payout)
    }

    /// Reserves `amount` from available vault balance for an approved `payee` until `expires_at`.
    pub fn create_earmark(
        env: Env,
        vault_id: u64,
        sender: Address,
        payee: Address,
        amount: i128,
        label: String,
        expires_at: u64,
    ) -> Result<u64, VaultError> {
        sender.require_auth();

        if amount <= 0 {
            return Err(VaultError::InvalidAmount);
        }
        if label.is_empty() {
            return Err(VaultError::EmptyLabel);
        }

        let mut vault = storage::get_vault(&env, vault_id)?;
        if vault.sender != sender {
            return Err(VaultError::Unauthorized);
        }
        if vault.paused {
            return Err(VaultError::VaultPaused);
        }

        let now = env.ledger().timestamp();
        if expires_at <= now {
            return Err(VaultError::InvalidExpiry);
        }

        let available = math::available_balance(vault.balance, vault.earmarked_balance)?;
        if available < amount {
            return Err(VaultError::InsufficientBalance);
        }

        let earmark_id = vault.next_earmark_id;
        vault.next_earmark_id = earmark_id.checked_add(1).ok_or(VaultError::Overflow)?;
        vault.earmarked_balance = vault
            .earmarked_balance
            .checked_add(amount)
            .ok_or(VaultError::Overflow)?;

        let earmark = EarmarkInfo {
            id: earmark_id,
            vault_id,
            payee: payee.clone(),
            amount,
            label: label.clone(),
            expires_at,
            status: EarmarkStatus::Active,
        };

        storage::set_earmark(&env, &earmark);
        storage::set_vault(&env, &vault);

        EarmarkCreated {
            vault_id,
            earmark_id,
            payee,
            amount,
            label,
            expires_at,
        }
        .publish(&env);

        Ok(earmark_id)
    }

    /// Atomically creates multiple earmarks in a single transaction.
    /// Each tuple is `(payee, amount, label, expires_at)`. Returns the created earmark IDs.
    pub fn create_earmarks(
        env: Env,
        vault_id: u64,
        sender: Address,
        items: Vec<(Address, i128, String, u64)>,
    ) -> Result<Vec<u64>, VaultError> {
        sender.require_auth();

        let mut vault = storage::get_vault(&env, vault_id)?;
        if vault.sender != sender {
            return Err(VaultError::Unauthorized);
        }
        if vault.paused {
            return Err(VaultError::VaultPaused);
        }

        if items.is_empty() {
            return Ok(Vec::new(&env));
        }

        // Pass 1: validate all items atomically before mutating any state.
        let now = env.ledger().timestamp();
        let mut total_amount: i128 = 0;
        for (_, amount, label, expires_at) in items.iter() {
            if amount <= 0 {
                return Err(VaultError::InvalidAmount);
            }
            if label.is_empty() {
                return Err(VaultError::EmptyLabel);
            }
            if expires_at <= now {
                return Err(VaultError::InvalidExpiry);
            }
            total_amount = total_amount
                .checked_add(amount)
                .ok_or(VaultError::Overflow)?;
        }

        let available = math::available_balance(vault.balance, vault.earmarked_balance)?;
        if available < total_amount {
            return Err(VaultError::InsufficientBalance);
        }

        let new_next_id = vault
            .next_earmark_id
            .checked_add(u64::from(items.len()))
            .ok_or(VaultError::Overflow)?;
        let new_earmarked = vault
            .earmarked_balance
            .checked_add(total_amount)
            .ok_or(VaultError::Overflow)?;

        // Pass 2: persist each earmark and emit events.
        let mut ids = Vec::new(&env);
        let mut current_id = vault.next_earmark_id;
        for (payee, amount, label, expires_at) in items.iter() {
            let earmark = EarmarkInfo {
                id: current_id,
                vault_id,
                payee: payee.clone(),
                amount,
                label: label.clone(),
                expires_at,
                status: EarmarkStatus::Active,
            };
            storage::set_earmark(&env, &earmark);

            EarmarkCreated {
                vault_id,
                earmark_id: current_id,
                payee,
                amount,
                label,
                expires_at,
            }
            .publish(&env);

            ids.push_back(current_id);
            current_id = current_id.checked_add(1).ok_or(VaultError::Overflow)?;
        }

        vault.next_earmark_id = new_next_id;
        vault.earmarked_balance = new_earmarked;
        storage::set_vault(&env, &vault);

        Ok(ids)
    }

    /// Releases an active, non-expired earmark strictly to its approved `payee`.
    /// May be authorized by either the vault sender or any active beneficiary of the vault.
    pub fn release_earmark(
        env: Env,
        vault_id: u64,
        earmark_id: u64,
        caller: Address,
    ) -> Result<i128, VaultError> {
        caller.require_auth();

        let mut vault = storage::get_vault(&env, vault_id)?;
        if vault.paused {
            return Err(VaultError::VaultPaused);
        }

        let is_sender = vault.sender == caller;
        let is_beneficiary = storage::has_beneficiary(&env, vault_id, &caller);
        if !is_sender && !is_beneficiary {
            return Err(VaultError::Unauthorized);
        }

        let mut earmark = storage::get_earmark(&env, vault_id, earmark_id)?;
        if earmark.status != EarmarkStatus::Active {
            return Err(VaultError::EarmarkNotActive);
        }

        let now = env.ledger().timestamp();
        if now >= earmark.expires_at {
            return Err(VaultError::EarmarkExpired);
        }

        earmark.status = EarmarkStatus::Released;
        vault.earmarked_balance = vault
            .earmarked_balance
            .checked_sub(earmark.amount)
            .ok_or(VaultError::InsufficientBalance)?;
        vault.balance = vault
            .balance
            .checked_sub(earmark.amount)
            .ok_or(VaultError::InsufficientBalance)?;

        let token_client = token::Client::new(&env, &vault.token);
        token_client.transfer(
            &env.current_contract_address(),
            &earmark.payee,
            &earmark.amount,
        );

        storage::set_earmark(&env, &earmark);
        storage::set_vault(&env, &vault);

        EarmarkReleased {
            vault_id,
            earmark_id,
            payee: earmark.payee,
            caller,
            amount: earmark.amount,
        }
        .publish(&env);

        Ok(earmark.amount)
    }

    /// Reclaims an expired earmark back into the vault's available (un-earmarked) balance.
    pub fn reclaim_earmark(
        env: Env,
        vault_id: u64,
        earmark_id: u64,
        sender: Address,
    ) -> Result<i128, VaultError> {
        sender.require_auth();

        let mut vault = storage::get_vault(&env, vault_id)?;
        if vault.sender != sender {
            return Err(VaultError::Unauthorized);
        }

        let mut earmark = storage::get_earmark(&env, vault_id, earmark_id)?;
        if earmark.status != EarmarkStatus::Active {
            return Err(VaultError::EarmarkNotActive);
        }

        let now = env.ledger().timestamp();
        if now < earmark.expires_at {
            return Err(VaultError::EarmarkNotExpired);
        }

        earmark.status = EarmarkStatus::Reclaimed;
        vault.earmarked_balance = vault
            .earmarked_balance
            .checked_sub(earmark.amount)
            .ok_or(VaultError::InsufficientBalance)?;

        storage::set_earmark(&env, &earmark);
        storage::set_vault(&env, &vault);

        EarmarkReclaimed {
            vault_id,
            earmark_id,
            sender,
            amount: earmark.amount,
        }
        .publish(&env);

        Ok(earmark.amount)
    }

    /// Extends the expiry timestamp of an active earmark.
    pub fn extend_earmark_expiry(
        env: Env,
        vault_id: u64,
        earmark_id: u64,
        sender: Address,
        new_expires_at: u64,
    ) -> Result<(), VaultError> {
        sender.require_auth();

        let vault = storage::get_vault(&env, vault_id)?;
        if vault.sender != sender {
            return Err(VaultError::Unauthorized);
        }

        let mut earmark = storage::get_earmark(&env, vault_id, earmark_id)?;
        if earmark.status != EarmarkStatus::Active {
            return Err(VaultError::EarmarkNotActive);
        }

        let now = env.ledger().timestamp();
        if new_expires_at <= earmark.expires_at || new_expires_at <= now {
            return Err(VaultError::InvalidExpiry);
        }

        let old_expires_at = earmark.expires_at;
        earmark.expires_at = new_expires_at;
        storage::set_earmark(&env, &earmark);

        EarmarkExpiryExtended {
            vault_id,
            earmark_id,
            sender,
            old_expires_at,
            new_expires_at,
        }
        .publish(&env);

        Ok(())
    }

    /// Updates the carry-over cap (in periods; `0` = uncapped) for future allowance settlements.
    pub fn set_carry_over_cap(
        env: Env,
        vault_id: u64,
        sender: Address,
        new_cap_periods: u32,
    ) -> Result<(), VaultError> {
        sender.require_auth();

        let mut vault = storage::get_vault(&env, vault_id)?;
        if vault.sender != sender {
            return Err(VaultError::Unauthorized);
        }

        vault.carry_over_cap_periods = new_cap_periods;
        storage::set_vault(&env, &vault);

        CarryOverCapUpdated {
            vault_id,
            sender,
            carry_over_cap_periods: new_cap_periods,
        }
        .publish(&env);

        Ok(())
    }

    /// Adds a new beneficiary or updates an existing beneficiary's allowance per period.
    pub fn update_beneficiary(
        env: Env,
        vault_id: u64,
        sender: Address,
        beneficiary: Address,
        allowance_per_period: i128,
    ) -> Result<(), VaultError> {
        sender.require_auth();

        if allowance_per_period <= 0 {
            return Err(VaultError::InvalidAmount);
        }

        let mut vault = storage::get_vault(&env, vault_id)?;
        if vault.sender != sender {
            return Err(VaultError::Unauthorized);
        }

        let now = env.ledger().timestamp();
        let info = if storage::has_beneficiary(&env, vault_id, &beneficiary) {
            let existing = storage::get_beneficiary(&env, vault_id, &beneficiary)?;
            let (settled_accrued, new_settled_at) = math::settle_accrued_allowance(
                &existing,
                vault.period_secs,
                vault.carry_over_cap_periods,
                now,
            )?;
            BeneficiaryInfo {
                address: beneficiary.clone(),
                allowance_per_period,
                last_settled_at: new_settled_at,
                accrued_unclaimed: settled_accrued,
                total_claimed: existing.total_claimed,
            }
        } else {
            if vault.beneficiary_list.len() >= MAX_BENEFICIARIES {
                return Err(VaultError::TooManyBeneficiaries);
            }
            vault.beneficiary_list.push_back(beneficiary.clone());
            storage::set_vault(&env, &vault);
            storage::add_beneficiary_vault(&env, &beneficiary, vault_id);
            BeneficiaryInfo {
                address: beneficiary.clone(),
                allowance_per_period,
                last_settled_at: now,
                accrued_unclaimed: 0,
                total_claimed: 0,
            }
        };

        storage::set_beneficiary(&env, vault_id, &info);

        BeneficiaryUpdated {
            vault_id,
            beneficiary,
            allowance_per_period,
        }
        .publish(&env);

        Ok(())
    }

    /// Removes a beneficiary from the vault.
    pub fn remove_beneficiary(
        env: Env,
        vault_id: u64,
        sender: Address,
        beneficiary: Address,
    ) -> Result<(), VaultError> {
        sender.require_auth();

        let mut vault = storage::get_vault(&env, vault_id)?;
        if vault.sender != sender {
            return Err(VaultError::Unauthorized);
        }
        if !storage::has_beneficiary(&env, vault_id, &beneficiary) {
            return Err(VaultError::BeneficiaryNotFound);
        }

        let mut updated = Vec::new(&env);
        for addr in vault.beneficiary_list.iter() {
            if addr != beneficiary {
                updated.push_back(addr);
            }
        }
        vault.beneficiary_list = updated;

        storage::remove_beneficiary_record(&env, vault_id, &beneficiary);
        storage::remove_beneficiary_vault(&env, &beneficiary, vault_id);
        storage::set_vault(&env, &vault);

        BeneficiaryRemoved {
            vault_id,
            beneficiary,
        }
        .publish(&env);

        Ok(())
    }

    /// Pauses deposits, claims, earmark creation, and earmark releases.
    pub fn pause(env: Env, vault_id: u64, sender: Address) -> Result<(), VaultError> {
        sender.require_auth();

        let mut vault = storage::get_vault(&env, vault_id)?;
        if vault.sender != sender {
            return Err(VaultError::Unauthorized);
        }

        vault.paused = true;
        storage::set_vault(&env, &vault);

        VaultPaused { vault_id, sender }.publish(&env);

        Ok(())
    }

    /// Unpauses a previously paused vault.
    pub fn unpause(env: Env, vault_id: u64, sender: Address) -> Result<(), VaultError> {
        sender.require_auth();

        let mut vault = storage::get_vault(&env, vault_id)?;
        if vault.sender != sender {
            return Err(VaultError::Unauthorized);
        }

        vault.paused = false;
        storage::set_vault(&env, &vault);

        VaultUnpaused { vault_id, sender }.publish(&env);

        Ok(())
    }

    /// Withdraws up to the un-earmarked balance back to the vault sender.
    pub fn withdraw_remaining(
        env: Env,
        vault_id: u64,
        sender: Address,
        amount: i128,
    ) -> Result<i128, VaultError> {
        sender.require_auth();

        if amount <= 0 {
            return Err(VaultError::InvalidAmount);
        }

        let mut vault = storage::get_vault(&env, vault_id)?;
        if vault.sender != sender {
            return Err(VaultError::Unauthorized);
        }

        let available = math::available_balance(vault.balance, vault.earmarked_balance)?;
        if available < amount {
            return Err(VaultError::InsufficientBalance);
        }

        vault.balance = vault
            .balance
            .checked_sub(amount)
            .ok_or(VaultError::InsufficientBalance)?;

        let token_client = token::Client::new(&env, &vault.token);
        token_client.transfer(&env.current_contract_address(), &sender, &amount);

        storage::set_vault(&env, &vault);

        RemainingWithdrawn {
            vault_id,
            sender,
            amount,
            new_balance: vault.balance,
        }
        .publish(&env);

        Ok(vault.balance)
    }

    /// Closes an empty vault (zero balance and zero earmarked balance) and cleans up storage.
    pub fn close_vault(env: Env, vault_id: u64, sender: Address) -> Result<(), VaultError> {
        sender.require_auth();

        let vault = storage::get_vault(&env, vault_id)?;
        if vault.sender != sender {
            return Err(VaultError::Unauthorized);
        }
        if vault.balance != 0 || vault.earmarked_balance != 0 {
            return Err(VaultError::VaultNotEmpty);
        }

        for addr in vault.beneficiary_list.iter() {
            storage::remove_beneficiary_record(&env, vault_id, &addr);
            storage::remove_beneficiary_vault(&env, &addr, vault_id);
        }

        storage::remove_sender_vault(&env, &sender, vault_id);
        storage::remove_vault(&env, vault_id);

        VaultClosed { vault_id, sender }.publish(&env);

        Ok(())
    }

    // -------------------------------------------------------------------------
    // Read-only views
    // -------------------------------------------------------------------------

    pub fn get_admin(env: Env) -> Result<Address, VaultError> {
        storage::get_admin(&env)
    }

    pub fn get_vault(env: Env, vault_id: u64) -> Result<VaultInfo, VaultError> {
        storage::get_vault(&env, vault_id)
    }

    pub fn get_available_balance(env: Env, vault_id: u64) -> Result<i128, VaultError> {
        let vault = storage::get_vault(&env, vault_id)?;
        math::available_balance(vault.balance, vault.earmarked_balance)
    }

    pub fn get_beneficiary(
        env: Env,
        vault_id: u64,
        beneficiary: Address,
    ) -> Result<BeneficiaryInfo, VaultError> {
        storage::get_beneficiary(&env, vault_id, &beneficiary)
    }

    pub fn get_beneficiaries(env: Env, vault_id: u64) -> Result<Vec<BeneficiaryInfo>, VaultError> {
        let vault = storage::get_vault(&env, vault_id)?;
        let mut out = Vec::new(&env);
        for addr in vault.beneficiary_list.iter() {
            if let Ok(info) = storage::get_beneficiary(&env, vault_id, &addr) {
                out.push_back(info);
            }
        }
        Ok(out)
    }

    pub fn get_beneficiaries_page(
        env: Env,
        vault_id: u64,
        offset: u32,
        limit: u32,
    ) -> Result<Vec<BeneficiaryInfo>, VaultError> {
        let vault = storage::get_vault(&env, vault_id)?;
        let total = vault.beneficiary_list.len();
        let mut out = Vec::new(&env);
        if limit == 0 || offset >= total {
            return Ok(out);
        }
        let end = offset.saturating_add(limit).min(total);
        for idx in offset..end {
            if let Some(addr) = vault.beneficiary_list.get(idx) {
                if let Ok(info) = storage::get_beneficiary(&env, vault_id, &addr) {
                    out.push_back(info);
                }
            }
        }
        Ok(out)
    }

    pub fn get_claimable_allowance(
        env: Env,
        vault_id: u64,
        beneficiary: Address,
    ) -> Result<i128, VaultError> {
        let vault = storage::get_vault(&env, vault_id)?;
        let info = storage::get_beneficiary(&env, vault_id, &beneficiary)?;
        let now = env.ledger().timestamp();
        let (total_accrued, _) = math::settle_accrued_allowance(
            &info,
            vault.period_secs,
            vault.carry_over_cap_periods,
            now,
        )?;
        let available = math::available_balance(vault.balance, vault.earmarked_balance)?;
        Ok(if total_accrued <= available {
            total_accrued
        } else {
            available
        })
    }

    pub fn get_earmark(
        env: Env,
        vault_id: u64,
        earmark_id: u64,
    ) -> Result<EarmarkInfo, VaultError> {
        storage::get_earmark(&env, vault_id, earmark_id)
    }

    pub fn get_earmarks(env: Env, vault_id: u64) -> Result<Vec<EarmarkInfo>, VaultError> {
        let vault = storage::get_vault(&env, vault_id)?;
        let mut out = Vec::new(&env);
        let mut id = 1u64;
        while id < vault.next_earmark_id {
            if let Ok(earmark) = storage::get_earmark(&env, vault_id, id) {
                out.push_back(earmark);
            }
            id = id.saturating_add(1);
        }
        Ok(out)
    }

    pub fn get_earmarks_page(
        env: Env,
        vault_id: u64,
        offset: u32,
        limit: u32,
    ) -> Result<Vec<EarmarkInfo>, VaultError> {
        let vault = storage::get_vault(&env, vault_id)?;
        let total = vault.next_earmark_id.saturating_sub(1);
        let mut out = Vec::new(&env);
        let offset_u64 = u64::from(offset);
        if limit == 0 || offset_u64 >= total {
            return Ok(out);
        }
        let mut id = 1u64.saturating_add(offset_u64);
        let end_id = id
            .saturating_add(u64::from(limit))
            .min(vault.next_earmark_id);
        while id < end_id {
            if let Ok(earmark) = storage::get_earmark(&env, vault_id, id) {
                out.push_back(earmark);
            }
            id = id.saturating_add(1);
        }
        Ok(out)
    }

    pub fn get_sender_vaults(env: Env, sender: Address) -> Vec<u64> {
        storage::get_sender_vaults(&env, &sender)
    }

    pub fn get_beneficiary_vaults(env: Env, beneficiary: Address) -> Vec<u64> {
        storage::get_beneficiary_vaults(&env, &beneficiary)
    }
}
