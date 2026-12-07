use soroban_sdk::{Address, Env, Vec};

use crate::errors::VaultError;
use crate::types::{BeneficiaryInfo, DataKey, EarmarkInfo, VaultInfo};

const INSTANCE_TTL_THRESHOLD: u32 = 17_280; // ~1 day
const INSTANCE_TTL_BUMP: u32 = 518_400; // ~30 days
const PERSISTENT_TTL_THRESHOLD: u32 = 17_280;
const PERSISTENT_TTL_BUMP: u32 = 518_400;

pub fn extend_instance(env: &Env) {
    env.storage()
        .instance()
        .extend_ttl(INSTANCE_TTL_THRESHOLD, INSTANCE_TTL_BUMP);
}

pub fn has_admin(env: &Env) -> bool {
    env.storage().instance().has(&DataKey::Admin)
}

pub fn get_admin(env: &Env) -> Result<Address, VaultError> {
    let admin: Address = env
        .storage()
        .instance()
        .get(&DataKey::Admin)
        .ok_or(VaultError::NotInitialized)?;
    extend_instance(env);
    Ok(admin)
}

pub fn set_admin(env: &Env, admin: &Address) {
    env.storage().instance().set(&DataKey::Admin, admin);
    extend_instance(env);
}

fn extend_persistent(env: &Env, key: &DataKey) {
    env.storage()
        .persistent()
        .extend_ttl(key, PERSISTENT_TTL_THRESHOLD, PERSISTENT_TTL_BUMP);
}

pub fn allocate_vault_id(env: &Env) -> Result<u64, VaultError> {
    let current: u64 = env
        .storage()
        .instance()
        .get(&DataKey::NextVaultId)
        .unwrap_or(1);
    let next = current.checked_add(1).ok_or(VaultError::Overflow)?;
    env.storage().instance().set(&DataKey::NextVaultId, &next);
    extend_instance(env);
    Ok(current)
}

pub fn get_vault(env: &Env, vault_id: u64) -> Result<VaultInfo, VaultError> {
    let key = DataKey::Vault(vault_id);
    let vault: VaultInfo = env
        .storage()
        .persistent()
        .get(&key)
        .ok_or(VaultError::VaultNotFound)?;
    extend_persistent(env, &key);
    Ok(vault)
}

pub fn set_vault(env: &Env, vault: &VaultInfo) {
    let key = DataKey::Vault(vault.id);
    env.storage().persistent().set(&key, vault);
    extend_persistent(env, &key);
    extend_instance(env);
}

pub fn remove_vault(env: &Env, vault_id: u64) {
    let key = DataKey::Vault(vault_id);
    env.storage().persistent().remove(&key);
    extend_instance(env);
}

pub fn get_beneficiary(
    env: &Env,
    vault_id: u64,
    beneficiary: &Address,
) -> Result<BeneficiaryInfo, VaultError> {
    let key = DataKey::Beneficiary(vault_id, beneficiary.clone());
    let info: BeneficiaryInfo = env
        .storage()
        .persistent()
        .get(&key)
        .ok_or(VaultError::BeneficiaryNotFound)?;
    extend_persistent(env, &key);
    Ok(info)
}

pub fn has_beneficiary(env: &Env, vault_id: u64, beneficiary: &Address) -> bool {
    let key = DataKey::Beneficiary(vault_id, beneficiary.clone());
    env.storage().persistent().has(&key)
}

pub fn set_beneficiary(env: &Env, vault_id: u64, info: &BeneficiaryInfo) {
    let key = DataKey::Beneficiary(vault_id, info.address.clone());
    env.storage().persistent().set(&key, info);
    extend_persistent(env, &key);
    extend_instance(env);
}

pub fn remove_beneficiary_record(env: &Env, vault_id: u64, beneficiary: &Address) {
    let key = DataKey::Beneficiary(vault_id, beneficiary.clone());
    env.storage().persistent().remove(&key);
    extend_instance(env);
}

pub fn get_earmark(env: &Env, vault_id: u64, earmark_id: u64) -> Result<EarmarkInfo, VaultError> {
    let key = DataKey::Earmark(vault_id, earmark_id);
    let earmark: EarmarkInfo = env
        .storage()
        .persistent()
        .get(&key)
        .ok_or(VaultError::EarmarkNotFound)?;
    extend_persistent(env, &key);
    Ok(earmark)
}

pub fn set_earmark(env: &Env, earmark: &EarmarkInfo) {
    let key = DataKey::Earmark(earmark.vault_id, earmark.id);
    env.storage().persistent().set(&key, earmark);
    extend_persistent(env, &key);
    extend_instance(env);
}

pub fn get_sender_vaults(env: &Env, sender: &Address) -> Vec<u64> {
    let key = DataKey::SenderVaults(sender.clone());
    let list: Vec<u64> = env
        .storage()
        .persistent()
        .get(&key)
        .unwrap_or_else(|| Vec::new(env));
    if !list.is_empty() {
        extend_persistent(env, &key);
    }
    list
}

pub fn add_sender_vault(env: &Env, sender: &Address, vault_id: u64) {
    let key = DataKey::SenderVaults(sender.clone());
    let mut list = get_sender_vaults(env, sender);
    if !list.contains(vault_id) {
        list.push_back(vault_id);
        env.storage().persistent().set(&key, &list);
        extend_persistent(env, &key);
    }
}

pub fn remove_sender_vault(env: &Env, sender: &Address, vault_id: u64) {
    let key = DataKey::SenderVaults(sender.clone());
    let list = get_sender_vaults(env, sender);
    let mut updated = Vec::new(env);
    for id in list.iter() {
        if id != vault_id {
            updated.push_back(id);
        }
    }
    if updated.is_empty() {
        env.storage().persistent().remove(&key);
    } else {
        env.storage().persistent().set(&key, &updated);
        extend_persistent(env, &key);
    }
}

pub fn get_beneficiary_vaults(env: &Env, beneficiary: &Address) -> Vec<u64> {
    let key = DataKey::BeneficiaryVaults(beneficiary.clone());
    let list: Vec<u64> = env
        .storage()
        .persistent()
        .get(&key)
        .unwrap_or_else(|| Vec::new(env));
    if !list.is_empty() {
        extend_persistent(env, &key);
    }
    list
}

pub fn add_beneficiary_vault(env: &Env, beneficiary: &Address, vault_id: u64) {
    let key = DataKey::BeneficiaryVaults(beneficiary.clone());
    let mut list = get_beneficiary_vaults(env, beneficiary);
    if !list.contains(vault_id) {
        list.push_back(vault_id);
        env.storage().persistent().set(&key, &list);
        extend_persistent(env, &key);
    }
}

pub fn remove_beneficiary_vault(env: &Env, beneficiary: &Address, vault_id: u64) {
    let key = DataKey::BeneficiaryVaults(beneficiary.clone());
    let list = get_beneficiary_vaults(env, beneficiary);
    let mut updated = Vec::new(env);
    for id in list.iter() {
        if id != vault_id {
            updated.push_back(id);
        }
    }
    env.storage().persistent().set(&key, &updated);
    if !updated.is_empty() {
        extend_persistent(env, &key);
    }
}
