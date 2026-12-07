#![cfg(test)]

use crate::{
    math::settle_accrued_allowance, BeneficiaryInfo, DataKey, EarmarkStatus, SendHomeVault,
    SendHomeVaultClient, VaultError, MAX_BENEFICIARIES,
};
use soroban_sdk::{
    testutils::{
        storage::{Instance as _, Persistent as _},
        Address as _, Events, Ledger,
    },
    token::{Client as TokenClient, StellarAssetClient},
    Address, Env, String, Vec,
};

struct TestFixture<'a> {
    env: Env,
    client: SendHomeVaultClient<'a>,
    token_id: Address,
    token: TokenClient<'a>,
    sender: Address,
    beneficiary_a: Address,
    beneficiary_b: Address,
    school_payee: Address,
    stranger: Address,
}

fn setup<'a>() -> TestFixture<'a> {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_000_000);

    let contract_id = env.register(SendHomeVault, ());
    let client = SendHomeVaultClient::new(&env, &contract_id);

    let token_issuer = Address::generate(&env);
    let token_sac = env.register_stellar_asset_contract_v2(token_issuer);
    let token_id = token_sac.address();
    let token = TokenClient::new(&env, &token_id);
    let token_admin = StellarAssetClient::new(&env, &token_id);

    let sender = Address::generate(&env);
    let beneficiary_a = Address::generate(&env);
    let beneficiary_b = Address::generate(&env);
    let school_payee = Address::generate(&env);
    let stranger = Address::generate(&env);

    token_admin.mint(&sender, &10_000_000_000); // 1,000 USDC (7 decimals)

    TestFixture {
        env,
        client,
        token_id,
        token,
        sender,
        beneficiary_a,
        beneficiary_b,
        school_payee,
        stranger,
    }
}

#[test]
fn test_create_vault_deposit_and_claim_with_carry_over_cap() {
    let f = setup();
    let mut bens = Vec::new(&f.env);
    bens.push_back((f.beneficiary_a.clone(), 100_000_000)); // 10 USDC / period
    bens.push_back((f.beneficiary_b.clone(), 50_000_000)); // 5 USDC / period

    let period_secs = 7 * 24 * 60 * 60; // weekly
    let vault_id = f
        .client
        .create_vault(&f.sender, &f.token_id, &bens, &period_secs, &2);
    assert_eq!(vault_id, 1);

    let new_balance = f.client.deposit(&vault_id, &f.sender, &1_000_000_000);
    assert_eq!(new_balance, 1_000_000_000);

    // Before first period elapses, nothing is claimable.
    assert_eq!(
        f.client.try_claim_allowance(&vault_id, &f.beneficiary_a),
        Err(Ok(VaultError::NothingToClaim))
    );

    // Advance 4 periods; carry-over cap is 2 periods => capped at 200_000_000.
    f.env
        .ledger()
        .set_timestamp(1_000_000 + 4 * period_secs + 123);
    assert_eq!(
        f.client
            .get_claimable_allowance(&vault_id, &f.beneficiary_a),
        200_000_000
    );

    let claimed = f.client.claim_allowance(&vault_id, &f.beneficiary_a);
    assert_eq!(claimed, 200_000_000);
    assert_eq!(f.token.balance(&f.beneficiary_a), 200_000_000);

    // Remainder of period should not be claimable until next full period.
    assert_eq!(
        f.client.try_claim_allowance(&vault_id, &f.beneficiary_a),
        Err(Ok(VaultError::NothingToClaim))
    );

    // Beneficiary B (uncapped up to 2 periods = 100_000_000) claims.
    let claimed_b = f.client.claim_allowance(&vault_id, &f.beneficiary_b);
    assert_eq!(claimed_b, 100_000_000);
}

#[test]
fn test_uncapped_carry_over_and_partial_balance_payout() {
    let f = setup();
    let mut bens = Vec::new(&f.env);
    bens.push_back((f.beneficiary_a.clone(), 100));

    let vault_id = f
        .client
        .create_vault(&f.sender, &f.token_id, &bens, &60, &0); // 0 = uncapped
    f.client.deposit(&vault_id, &f.sender, &250);

    // 4 periods elapsed => 400 accrued, but vault only has 250.
    f.env.ledger().set_timestamp(1_000_000 + 4 * 60);
    assert_eq!(
        f.client
            .get_claimable_allowance(&vault_id, &f.beneficiary_a),
        250
    );

    let claimed = f.client.claim_allowance(&vault_id, &f.beneficiary_a);
    assert_eq!(claimed, 250);

    let info = f.client.get_beneficiary(&vault_id, &f.beneficiary_a);
    assert_eq!(info.accrued_unclaimed, 150);
    assert_eq!(info.total_claimed, 250);

    // Sender tops up vault; beneficiary can immediately claim the remaining 150.
    f.client.deposit(&vault_id, &f.sender, &200);
    let claimed_rest = f.client.claim_allowance(&vault_id, &f.beneficiary_a);
    assert_eq!(claimed_rest, 150);
}

#[test]
fn test_earmark_create_release_and_expiry_reclaim() {
    let f = setup();
    let mut bens = Vec::new(&f.env);
    bens.push_back((f.beneficiary_a.clone(), 100));

    let vault_id = f
        .client
        .create_vault(&f.sender, &f.token_id, &bens, &100, &0);
    f.client.deposit(&vault_id, &f.sender, &1_000);

    let school_label = String::from_str(&f.env, "Lagos Secondary School Fees");
    let earmark_id = f.client.create_earmark(
        &vault_id,
        &f.sender,
        &f.school_payee,
        &600,
        &school_label,
        &1_005_000,
    );
    assert_eq!(earmark_id, 1);

    // Earmarked funds cannot be withdrawn by sender via withdraw_remaining.
    assert_eq!(
        f.client.try_withdraw_remaining(&vault_id, &f.sender, &500),
        Err(Ok(VaultError::InsufficientBalance))
    );

    // Stranger cannot release earmark.
    assert_eq!(
        f.client
            .try_release_earmark(&vault_id, &earmark_id, &f.stranger),
        Err(Ok(VaultError::Unauthorized))
    );

    // Beneficiary releases earmark -> funds go strictly to school_payee.
    let released = f
        .client
        .release_earmark(&vault_id, &earmark_id, &f.beneficiary_a);
    assert_eq!(released, 600);
    assert_eq!(f.token.balance(&f.school_payee), 600);
    assert_eq!(
        f.client.get_earmark(&vault_id, &earmark_id).status,
        EarmarkStatus::Released
    );

    // Cannot release twice.
    assert_eq!(
        f.client
            .try_release_earmark(&vault_id, &earmark_id, &f.sender),
        Err(Ok(VaultError::EarmarkNotActive))
    );

    // Create second earmark and let it expire -> reclaim returns it to available balance.
    let clinic_label = String::from_str(&f.env, "Clinic Checkup");
    let earmark_2 = f.client.create_earmark(
        &vault_id,
        &f.sender,
        &f.school_payee,
        &300,
        &clinic_label,
        &1_002_000,
    );

    assert_eq!(
        f.client
            .try_reclaim_earmark(&vault_id, &earmark_2, &f.sender),
        Err(Ok(VaultError::EarmarkNotExpired))
    );

    f.env.ledger().set_timestamp(1_002_000);

    // Expired earmark cannot be released.
    assert_eq!(
        f.client
            .try_release_earmark(&vault_id, &earmark_2, &f.sender),
        Err(Ok(VaultError::EarmarkExpired))
    );

    let reclaimed = f.client.reclaim_earmark(&vault_id, &earmark_2, &f.sender);
    assert_eq!(reclaimed, 300);
    assert_eq!(
        f.client.get_earmark(&vault_id, &earmark_2).status,
        EarmarkStatus::Reclaimed
    );

    // Sender can now withdraw the full 400 remaining balance.
    let bal_after = f.client.withdraw_remaining(&vault_id, &f.sender, &400);
    assert_eq!(bal_after, 0);
}

#[test]
fn test_beneficiary_management_pause_and_all_error_variants() {
    let f = setup();

    // InvalidPeriod
    let empty_bens: Vec<(Address, i128)> = Vec::new(&f.env);
    assert_eq!(
        f.client
            .try_create_vault(&f.sender, &f.token_id, &empty_bens, &0, &0),
        Err(Ok(VaultError::InvalidPeriod))
    );

    // InvalidAmount in beneficiary list
    let mut bad_bens = Vec::new(&f.env);
    bad_bens.push_back((f.beneficiary_a.clone(), 0));
    assert_eq!(
        f.client
            .try_create_vault(&f.sender, &f.token_id, &bad_bens, &60, &0),
        Err(Ok(VaultError::InvalidAmount))
    );

    // DuplicateBeneficiary
    let mut dup_bens = Vec::new(&f.env);
    dup_bens.push_back((f.beneficiary_a.clone(), 50));
    dup_bens.push_back((f.beneficiary_a.clone(), 100));
    assert_eq!(
        f.client
            .try_create_vault(&f.sender, &f.token_id, &dup_bens, &60, &0),
        Err(Ok(VaultError::DuplicateBeneficiary))
    );

    // VaultNotFound
    assert_eq!(
        f.client.try_get_vault(&999),
        Err(Ok(VaultError::VaultNotFound))
    );

    // Valid vault
    let mut bens = Vec::new(&f.env);
    bens.push_back((f.beneficiary_a.clone(), 50));
    let vault_id = f
        .client
        .create_vault(&f.sender, &f.token_id, &bens, &60, &0);

    // Unauthorized sender calls
    assert_eq!(
        f.client.try_deposit(&vault_id, &f.stranger, &100),
        Err(Ok(VaultError::Unauthorized))
    );
    assert_eq!(
        f.client.try_pause(&vault_id, &f.stranger),
        Err(Ok(VaultError::Unauthorized))
    );

    // InvalidAmount on deposit
    assert_eq!(
        f.client.try_deposit(&vault_id, &f.sender, &0),
        Err(Ok(VaultError::InvalidAmount))
    );

    f.client.deposit(&vault_id, &f.sender, &500);

    // EmptyLabel & InvalidExpiry on create_earmark
    assert_eq!(
        f.client.try_create_earmark(
            &vault_id,
            &f.sender,
            &f.school_payee,
            &100,
            &String::from_str(&f.env, ""),
            &1_000_500
        ),
        Err(Ok(VaultError::EmptyLabel))
    );
    assert_eq!(
        f.client.try_create_earmark(
            &vault_id,
            &f.sender,
            &f.school_payee,
            &100,
            &String::from_str(&f.env, "Rent"),
            &1_000_000
        ),
        Err(Ok(VaultError::InvalidExpiry))
    );

    // EarmarkNotFound
    assert_eq!(
        f.client.try_get_earmark(&vault_id, &42),
        Err(Ok(VaultError::EarmarkNotFound))
    );

    // Pause blocks deposit, claim, create_earmark
    f.client.pause(&vault_id, &f.sender);
    assert_eq!(
        f.client.try_deposit(&vault_id, &f.sender, &100),
        Err(Ok(VaultError::VaultPaused))
    );
    assert_eq!(
        f.client.try_claim_allowance(&vault_id, &f.beneficiary_a),
        Err(Ok(VaultError::VaultPaused))
    );
    f.client.unpause(&vault_id, &f.sender);

    // Add beneficiary_b, update beneficiary_a, remove beneficiary_a
    f.client
        .update_beneficiary(&vault_id, &f.sender, &f.beneficiary_b, &75);
    f.client
        .update_beneficiary(&vault_id, &f.sender, &f.beneficiary_a, &80);
    assert_eq!(f.client.get_beneficiaries(&vault_id).len(), 2);

    f.client
        .remove_beneficiary(&vault_id, &f.sender, &f.beneficiary_a);
    assert_eq!(
        f.client.try_get_beneficiary(&vault_id, &f.beneficiary_a),
        Err(Ok(VaultError::BeneficiaryNotFound))
    );
    assert_eq!(
        f.client
            .try_remove_beneficiary(&vault_id, &f.sender, &f.beneficiary_a),
        Err(Ok(VaultError::BeneficiaryNotFound))
    );
}

#[test]
fn test_auth_failure_without_mock_all_auths() {
    let env = Env::default();
    let contract_id = env.register(SendHomeVault, ());
    let client = SendHomeVaultClient::new(&env, &contract_id);

    let sender = Address::generate(&env);
    let token = Address::generate(&env);
    let bens = Vec::new(&env);

    // Without mock_all_auths, require_auth() rejects unauthenticated calls.
    let res = client.try_create_vault(&sender, &token, &bens, &60, &0);
    assert!(res.is_err());
}

#[test]
fn test_multi_step_family_remittance_scenario() {
    let f = setup();
    let period = 86_400; // daily

    // 1. Sender creates a vault with 2 beneficiaries
    let mut bens = Vec::new(&f.env);
    bens.push_back((f.beneficiary_a.clone(), 25_000_000)); // 2.5 USDC/day
    bens.push_back((f.beneficiary_b.clone(), 15_000_000)); // 1.5 USDC/day
    let vault_id = f
        .client
        .create_vault(&f.sender, &f.token_id, &bens, &period, &3);

    // 2. Sender funds vault with 500 USDC
    f.client.deposit(&vault_id, &f.sender, &5_000_000_000);

    // 3. Sender earmarks 120 USDC for school fees
    let earmark_id = f.client.create_earmark(
        &vault_id,
        &f.sender,
        &f.school_payee,
        &1_200_000_000,
        &String::from_str(&f.env, "Term 2 Tuition"),
        &(1_000_000 + 10 * period),
    );

    // 4. Advance 2 days -> beneficiaries claim allowances
    f.env.ledger().set_timestamp(1_000_000 + 2 * period);
    let claimed_a = f.client.claim_allowance(&vault_id, &f.beneficiary_a);
    let claimed_b = f.client.claim_allowance(&vault_id, &f.beneficiary_b);
    assert_eq!(claimed_a, 50_000_000);
    assert_eq!(claimed_b, 30_000_000);

    // 5. Beneficiary A releases school tuition earmark to approved school address
    f.client
        .release_earmark(&vault_id, &earmark_id, &f.beneficiary_a);
    assert!(!f.env.events().all().events().is_empty());
    assert_eq!(f.token.balance(&f.school_payee), 1_200_000_000);

    // 6. Verify sender & beneficiary index lists
    assert_eq!(f.client.get_sender_vaults(&f.sender).len(), 1);
    assert_eq!(f.client.get_beneficiary_vaults(&f.beneficiary_a).len(), 1);
}

#[test]
fn test_create_vault_emits_initial_beneficiary_updated_events() {
    let f = setup();
    let mut bens = Vec::new(&f.env);
    bens.push_back((f.beneficiary_a.clone(), 100_000_000));
    bens.push_back((f.beneficiary_b.clone(), 50_000_000));

    let vault_id = f
        .client
        .create_vault(&f.sender, &f.token_id, &bens, &86_400, &0);
    assert_eq!(vault_id, 1);

    // 2 BeneficiaryUpdated events + 1 VaultCreated event = 3 events
    let events = f.env.events().all();
    assert_eq!(events.events().len(), 3);
}

#[test]
fn test_admin_initialize_and_double_init_rejected() {
    let f = setup();

    // Before initialization, get_admin returns NotInitialized
    assert_eq!(
        f.client.try_get_admin(),
        Err(Ok(VaultError::NotInitialized))
    );

    // Initialize with sender as admin
    f.client.initialize(&f.sender);
    assert_eq!(f.client.get_admin(), f.sender);

    // Second initialize call is rejected
    assert_eq!(
        f.client.try_initialize(&f.stranger),
        Err(Ok(VaultError::AlreadyInitialized))
    );
}

#[test]
fn test_max_beneficiaries_cap() {
    let f = setup();

    // 26 beneficiaries exceeds MAX_BENEFICIARIES (25).
    let mut too_many = Vec::new(&f.env);
    for _ in 0..=MAX_BENEFICIARIES {
        too_many.push_back((Address::generate(&f.env), 100));
    }
    assert_eq!(
        f.client
            .try_create_vault(&f.sender, &f.token_id, &too_many, &60, &0),
        Err(Ok(VaultError::TooManyBeneficiaries))
    );

    // Exactly MAX_BENEFICIARIES succeeds.
    let mut at_cap = Vec::new(&f.env);
    let mut first_ben = None;
    for _ in 0..MAX_BENEFICIARIES {
        let addr = Address::generate(&f.env);
        if first_ben.is_none() {
            first_ben = Some(addr.clone());
        }
        at_cap.push_back((addr, 100));
    }
    let first_ben = first_ben.unwrap();
    let vault_id = f
        .client
        .create_vault(&f.sender, &f.token_id, &at_cap, &60, &0);
    assert_eq!(
        f.client.get_beneficiaries(&vault_id).len(),
        MAX_BENEFICIARIES
    );

    // Adding a 26th new beneficiary via update_beneficiary is rejected.
    let extra = Address::generate(&f.env);
    assert_eq!(
        f.client
            .try_update_beneficiary(&vault_id, &f.sender, &extra, &100),
        Err(Ok(VaultError::TooManyBeneficiaries))
    );

    // Updating an existing beneficiary while at capacity succeeds.
    f.client
        .update_beneficiary(&vault_id, &f.sender, &first_ben, &250);
    assert_eq!(
        f.client
            .get_beneficiary(&vault_id, &first_ben)
            .allowance_per_period,
        250
    );

    // Removing one beneficiary frees a slot for a new one.
    f.client
        .remove_beneficiary(&vault_id, &f.sender, &first_ben);
    f.client
        .update_beneficiary(&vault_id, &f.sender, &extra, &150);
    assert_eq!(
        f.client.get_beneficiaries(&vault_id).len(),
        MAX_BENEFICIARIES
    );
}

#[test]
fn test_set_carry_over_cap() {
    let f = setup();
    let mut bens = Vec::new(&f.env);
    bens.push_back((f.beneficiary_a.clone(), 100));

    let period_secs = 60;
    let vault_id = f
        .client
        .create_vault(&f.sender, &f.token_id, &bens, &period_secs, &2);
    f.client.deposit(&vault_id, &f.sender, &1_000);

    // Unauthorized caller rejected.
    assert_eq!(
        f.client.try_set_carry_over_cap(&vault_id, &f.stranger, &3),
        Err(Ok(VaultError::Unauthorized))
    );

    // Advance 4 periods -> initially capped at 2 * 100 = 200.
    f.env.ledger().set_timestamp(1_000_000 + 4 * period_secs);
    assert_eq!(
        f.client
            .get_claimable_allowance(&vault_id, &f.beneficiary_a),
        200
    );

    // Relax cap to 3 -> claimable becomes 300.
    f.client.set_carry_over_cap(&vault_id, &f.sender, &3);
    assert_eq!(
        f.client
            .get_claimable_allowance(&vault_id, &f.beneficiary_a),
        300
    );

    // Set cap to 0 (uncapped) -> claimable becomes 400.
    f.client.set_carry_over_cap(&vault_id, &f.sender, &0);
    assert_eq!(
        f.client
            .get_claimable_allowance(&vault_id, &f.beneficiary_a),
        400
    );
    let claimed = f.client.claim_allowance(&vault_id, &f.beneficiary_a);
    assert_eq!(claimed, 400);
}

#[test]
fn test_extend_earmark_expiry() {
    let f = setup();
    let mut bens = Vec::new(&f.env);
    bens.push_back((f.beneficiary_a.clone(), 100));

    let vault_id = f
        .client
        .create_vault(&f.sender, &f.token_id, &bens, &60, &0);
    f.client.deposit(&vault_id, &f.sender, &1_000);

    let earmark_id = f.client.create_earmark(
        &vault_id,
        &f.sender,
        &f.school_payee,
        &500,
        &String::from_str(&f.env, "Tuition"),
        &1_005_000,
    );

    // Unauthorized caller rejected.
    assert_eq!(
        f.client
            .try_extend_earmark_expiry(&vault_id, &earmark_id, &f.stranger, &1_010_000),
        Err(Ok(VaultError::Unauthorized))
    );

    // Non-increasing expiry rejected.
    assert_eq!(
        f.client
            .try_extend_earmark_expiry(&vault_id, &earmark_id, &f.sender, &1_005_000),
        Err(Ok(VaultError::InvalidExpiry))
    );

    // Valid extension updates expires_at.
    f.client
        .extend_earmark_expiry(&vault_id, &earmark_id, &f.sender, &1_010_000);
    assert_eq!(
        f.client.get_earmark(&vault_id, &earmark_id).expires_at,
        1_010_000
    );

    // Advance past original expiry (1_005_000), before new expiry (1_010_000).
    f.env.ledger().set_timestamp(1_006_000);
    assert_eq!(
        f.client
            .try_reclaim_earmark(&vault_id, &earmark_id, &f.sender),
        Err(Ok(VaultError::EarmarkNotExpired))
    );

    // Releasing still works before the extended expiry.
    let released = f
        .client
        .release_earmark(&vault_id, &earmark_id, &f.beneficiary_a);
    assert_eq!(released, 500);

    // Extending a released earmark is rejected.
    assert_eq!(
        f.client
            .try_extend_earmark_expiry(&vault_id, &earmark_id, &f.sender, &1_020_000),
        Err(Ok(VaultError::EarmarkNotActive))
    );

    // Create another earmark and advance past its expiry without reclaiming yet.
    let earmark_2 = f.client.create_earmark(
        &vault_id,
        &f.sender,
        &f.school_payee,
        &200,
        &String::from_str(&f.env, "Clinic"),
        &1_008_000,
    );
    f.env.ledger().set_timestamp(1_012_000);

    // Extending to a timestamp > old_expires_at but <= now is rejected.
    assert_eq!(
        f.client
            .try_extend_earmark_expiry(&vault_id, &earmark_2, &f.sender, &1_010_000),
        Err(Ok(VaultError::InvalidExpiry))
    );

    // Extending to > now revives the active earmark's deadline.
    f.client
        .extend_earmark_expiry(&vault_id, &earmark_2, &f.sender, &1_015_000);
    assert_eq!(
        f.client.release_earmark(&vault_id, &earmark_2, &f.sender),
        200
    );
}

#[test]
fn test_create_earmarks_batch_and_atomic_validation() {
    let f = setup();
    let mut bens = Vec::new(&f.env);
    bens.push_back((f.beneficiary_a.clone(), 100));

    let vault_id = f
        .client
        .create_vault(&f.sender, &f.token_id, &bens, &60, &0);
    f.client.deposit(&vault_id, &f.sender, &1_000);

    // Empty batch succeeds and returns empty Vec.
    let empty: Vec<(Address, i128, String, u64)> = Vec::new(&f.env);
    assert_eq!(
        f.client.create_earmarks(&vault_id, &f.sender, &empty).len(),
        0
    );

    // Atomic validation: 2nd item has empty label -> whole batch fails, state untouched.
    let mut bad_label_batch = Vec::new(&f.env);
    bad_label_batch.push_back((
        f.school_payee.clone(),
        200,
        String::from_str(&f.env, "Rent"),
        1_005_000,
    ));
    bad_label_batch.push_back((
        f.school_payee.clone(),
        300,
        String::from_str(&f.env, ""),
        1_005_000,
    ));
    assert_eq!(
        f.client
            .try_create_earmarks(&vault_id, &f.sender, &bad_label_batch),
        Err(Ok(VaultError::EmptyLabel))
    );
    let vault_after_fail = f.client.get_vault(&vault_id);
    assert_eq!(vault_after_fail.next_earmark_id, 1);
    assert_eq!(vault_after_fail.earmarked_balance, 0);

    // Atomic validation: aggregate exceeds available balance (600 + 500 > 1_000).
    let mut over_budget = Vec::new(&f.env);
    over_budget.push_back((
        f.school_payee.clone(),
        600,
        String::from_str(&f.env, "Rent"),
        1_005_000,
    ));
    over_budget.push_back((
        f.school_payee.clone(),
        500,
        String::from_str(&f.env, "Tuition"),
        1_005_000,
    ));
    assert_eq!(
        f.client
            .try_create_earmarks(&vault_id, &f.sender, &over_budget),
        Err(Ok(VaultError::InsufficientBalance))
    );
    assert_eq!(f.client.get_vault(&vault_id).next_earmark_id, 1);

    // Valid batch of 3 earmarks succeeds atomically.
    let mut valid_batch = Vec::new(&f.env);
    valid_batch.push_back((
        f.school_payee.clone(),
        300,
        String::from_str(&f.env, "Rent"),
        1_005_000,
    ));
    valid_batch.push_back((
        f.school_payee.clone(),
        200,
        String::from_str(&f.env, "Utilities"),
        1_006_000,
    ));
    valid_batch.push_back((
        f.school_payee.clone(),
        400,
        String::from_str(&f.env, "Tuition"),
        1_007_000,
    ));

    let ids = f.client.create_earmarks(&vault_id, &f.sender, &valid_batch);
    assert_eq!(ids.len(), 3);
    assert_eq!(ids.get(0), Some(1));
    assert_eq!(ids.get(1), Some(2));
    assert_eq!(ids.get(2), Some(3));

    let vault = f.client.get_vault(&vault_id);
    assert_eq!(vault.earmarked_balance, 900);
    assert_eq!(vault.next_earmark_id, 4);
}

#[test]
fn test_close_vault_cleanup_and_guards() {
    let f = setup();
    let mut bens = Vec::new(&f.env);
    bens.push_back((f.beneficiary_a.clone(), 100));
    bens.push_back((f.beneficiary_b.clone(), 50));

    let vault_id = f
        .client
        .create_vault(&f.sender, &f.token_id, &bens, &60, &0);
    f.client.deposit(&vault_id, &f.sender, &500);

    // Unauthorized caller rejected.
    assert_eq!(
        f.client.try_close_vault(&vault_id, &f.stranger),
        Err(Ok(VaultError::Unauthorized))
    );

    // Non-empty vault cannot be closed.
    assert_eq!(
        f.client.try_close_vault(&vault_id, &f.sender),
        Err(Ok(VaultError::VaultNotEmpty))
    );

    // Withdraw remaining balance to 0, then close_vault succeeds.
    f.client.withdraw_remaining(&vault_id, &f.sender, &500);
    f.client.close_vault(&vault_id, &f.sender);

    assert_eq!(
        f.client.try_get_vault(&vault_id),
        Err(Ok(VaultError::VaultNotFound))
    );
    assert_eq!(
        f.client.try_get_beneficiary(&vault_id, &f.beneficiary_a),
        Err(Ok(VaultError::BeneficiaryNotFound))
    );
    assert!(!f.client.get_sender_vaults(&f.sender).contains(vault_id));
    assert!(!f
        .client
        .get_beneficiary_vaults(&f.beneficiary_a)
        .contains(vault_id));
    assert!(!f
        .client
        .get_beneficiary_vaults(&f.beneficiary_b)
        .contains(vault_id));
}

#[test]
fn test_available_balance_and_paginated_views() {
    let f = setup();

    assert_eq!(
        f.client.try_get_available_balance(&999),
        Err(Ok(VaultError::VaultNotFound))
    );

    let mut bens = Vec::new(&f.env);
    for idx in 1..=5 {
        bens.push_back((Address::generate(&f.env), idx * 10));
    }
    let vault_id = f
        .client
        .create_vault(&f.sender, &f.token_id, &bens, &60, &0);
    assert_eq!(f.client.get_available_balance(&vault_id), 0);

    f.client.deposit(&vault_id, &f.sender, &1_000);
    assert_eq!(f.client.get_available_balance(&vault_id), 1_000);

    // Create 5 earmarks (100 each) -> available drops to 500.
    let mut batch = Vec::new(&f.env);
    for _ in 0..5 {
        batch.push_back((
            f.school_payee.clone(),
            100,
            String::from_str(&f.env, "Expense"),
            1_005_000,
        ));
    }
    f.client.create_earmarks(&vault_id, &f.sender, &batch);
    assert_eq!(f.client.get_available_balance(&vault_id), 500);

    // Release earmark 1 -> balance drops by 100, earmarked drops by 100, available stays 500.
    f.client.release_earmark(&vault_id, &1, &f.sender);
    assert_eq!(f.client.get_available_balance(&vault_id), 500);

    // Expire and reclaim earmark 2 -> available increases to 600.
    f.env.ledger().set_timestamp(1_005_000);
    f.client.reclaim_earmark(&vault_id, &2, &f.sender);
    assert_eq!(f.client.get_available_balance(&vault_id), 600);

    // Paginated beneficiaries: 5 items total.
    let b_p1 = f.client.get_beneficiaries_page(&vault_id, &0, &2);
    assert_eq!(b_p1.len(), 2);
    assert_eq!(b_p1.get(0).unwrap().allowance_per_period, 10);
    assert_eq!(b_p1.get(1).unwrap().allowance_per_period, 20);

    let b_p2 = f.client.get_beneficiaries_page(&vault_id, &2, &2);
    assert_eq!(b_p2.len(), 2);
    assert_eq!(b_p2.get(0).unwrap().allowance_per_period, 30);

    let b_p3 = f.client.get_beneficiaries_page(&vault_id, &4, &2);
    assert_eq!(b_p3.len(), 1);
    assert_eq!(b_p3.get(0).unwrap().allowance_per_period, 50);

    assert_eq!(f.client.get_beneficiaries_page(&vault_id, &5, &2).len(), 0);
    assert_eq!(f.client.get_beneficiaries_page(&vault_id, &0, &0).len(), 0);

    // Paginated earmarks: 5 items total (IDs 1..=5).
    let e_p1 = f.client.get_earmarks_page(&vault_id, &0, &2);
    assert_eq!(e_p1.len(), 2);
    assert_eq!(e_p1.get(0).unwrap().id, 1);
    assert_eq!(e_p1.get(1).unwrap().id, 2);

    let e_p2 = f.client.get_earmarks_page(&vault_id, &2, &2);
    assert_eq!(e_p2.len(), 2);
    assert_eq!(e_p2.get(0).unwrap().id, 3);
    assert_eq!(e_p2.get(1).unwrap().id, 4);

    let e_p3 = f.client.get_earmarks_page(&vault_id, &4, &2);
    assert_eq!(e_p3.len(), 1);
    assert_eq!(e_p3.get(0).unwrap().id, 5);

    assert_eq!(f.client.get_earmarks_page(&vault_id, &5, &2).len(), 0);
    assert_eq!(f.client.get_earmarks_page(&vault_id, &0, &0).len(), 0);
}

#[test]
fn test_settle_accrued_allowance_edge_cases_and_invariants() {
    let env = Env::default();
    let addr = Address::generate(&env);

    // period_secs == 0 -> InvalidPeriod
    let base_info = BeneficiaryInfo {
        address: addr.clone(),
        allowance_per_period: 100,
        last_settled_at: 1_000,
        accrued_unclaimed: 50,
        total_claimed: 0,
    };
    assert_eq!(
        settle_accrued_allowance(&base_info, 0, 0, 2_000),
        Err(VaultError::InvalidPeriod)
    );

    // now <= last_settled_at -> unchanged
    assert_eq!(
        settle_accrued_allowance(&base_info, 60, 2, 1_000),
        Ok((50, 1_000))
    );
    assert_eq!(
        settle_accrued_allowance(&base_info, 60, 2, 500),
        Ok((50, 1_000))
    );

    // Overflow on extreme u64::MAX elapsed periods with i128::MAX allowance
    let max_info = BeneficiaryInfo {
        address: addr.clone(),
        allowance_per_period: i128::MAX,
        last_settled_at: 0,
        accrued_unclaimed: 0,
        total_claimed: 0,
    };
    assert_eq!(
        settle_accrued_allowance(&max_info, 1, 0, u64::MAX),
        Err(VaultError::Overflow)
    );

    // u64::MAX timestamp with small allowance and carry-over cap works without overflow
    let small_info = BeneficiaryInfo {
        address: addr.clone(),
        allowance_per_period: 1,
        last_settled_at: 0,
        accrued_unclaimed: 0,
        total_claimed: 0,
    };
    assert_eq!(
        settle_accrued_allowance(&small_info, 1, 5, u64::MAX),
        Ok((5, u64::MAX))
    );

    // Deterministic xorshift64 sweep over 500 parameter combinations
    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next_rand = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };

    for _ in 0..500 {
        let allowance = i128::from((next_rand() % 1_000_000_000) + 1);
        let period_secs = (next_rand() % 2_592_000) + 1;
        let cap = (next_rand() % 101) as u32;
        let last_settled_at = next_rand() % 1_000_000_000;
        let delta_secs = next_rand() % (period_secs * 200);
        let now = last_settled_at + delta_secs;
        let accrued_unclaimed = i128::from(next_rand() % 1_000_000_000);

        let info = BeneficiaryInfo {
            address: addr.clone(),
            allowance_per_period: allowance,
            last_settled_at,
            accrued_unclaimed,
            total_claimed: 0,
        };

        let (total, new_settled_at) =
            settle_accrued_allowance(&info, period_secs, cap, now).unwrap();

        assert!(new_settled_at >= last_settled_at && new_settled_at <= now);
        assert_eq!((new_settled_at - last_settled_at) % period_secs, 0);

        let elapsed_periods = delta_secs / period_secs;
        if elapsed_periods > 0 && cap > 0 {
            assert!(total <= allowance * i128::from(cap));
        }
        if cap == 0 {
            assert!(total >= accrued_unclaimed);
        }
    }
}

#[test]
fn test_storage_ttl_extensions_across_ledger_advances() {
    let f = setup();
    f.env.ledger().with_mut(|li| {
        li.sequence_number = 100;
        li.max_entry_ttl = 1_000_000;
    });

    let mut bens = Vec::new(&f.env);
    bens.push_back((f.beneficiary_a.clone(), 100));
    let vault_id = f
        .client
        .create_vault(&f.sender, &f.token_id, &bens, &60, &0);
    f.client.deposit(&vault_id, &f.sender, &500);
    let earmark_id = f.client.create_earmark(
        &vault_id,
        &f.sender,
        &f.school_payee,
        &200,
        &String::from_str(&f.env, "School"),
        &1_005_000,
    );

    // Advance ledger sequence close to the 518_400 bump (below the 17_280 threshold).
    f.env.ledger().with_mut(|li| {
        li.sequence_number = 510_000;
    });

    f.env.as_contract(&f.client.address, || {
        assert!(
            f.env
                .storage()
                .persistent()
                .get_ttl(&DataKey::Vault(vault_id))
                < 17_280
        );
    });

    // Reading vault, beneficiary, and earmark extends their persistent TTLs back to 518_400.
    let _ = f.client.get_vault(&vault_id);
    let _ = f.client.get_beneficiary(&vault_id, &f.beneficiary_a);
    let _ = f.client.get_earmark(&vault_id, &earmark_id);
    // Writing (deposit) also extends instance TTL back to 518_400.
    f.client.deposit(&vault_id, &f.sender, &100);

    f.env.as_contract(&f.client.address, || {
        assert_eq!(
            f.env
                .storage()
                .persistent()
                .get_ttl(&DataKey::Vault(vault_id)),
            518_400
        );
        assert_eq!(
            f.env
                .storage()
                .persistent()
                .get_ttl(&DataKey::Beneficiary(vault_id, f.beneficiary_a.clone())),
            518_400
        );
        assert_eq!(
            f.env
                .storage()
                .persistent()
                .get_ttl(&DataKey::Earmark(vault_id, earmark_id)),
            518_400
        );
        assert_eq!(f.env.storage().instance().get_ttl(), 518_400);
    });
}
