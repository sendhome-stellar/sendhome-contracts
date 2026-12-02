use crate::errors::VaultError;
use crate::types::BeneficiaryInfo;

/// Settles accrued allowance up to `now` using checked arithmetic and applies the carry-over cap.
/// Returns `(total_claimable, settled_timestamp)`.
pub fn settle_accrued_allowance(
    info: &BeneficiaryInfo,
    period_secs: u64,
    carry_over_cap_periods: u32,
    now: u64,
) -> Result<(i128, u64), VaultError> {
    if period_secs == 0 {
        return Err(VaultError::InvalidPeriod);
    }
    if now <= info.last_settled_at {
        return Ok((info.accrued_unclaimed, info.last_settled_at));
    }

    let elapsed_secs = now
        .checked_sub(info.last_settled_at)
        .ok_or(VaultError::Overflow)?;
    let elapsed_periods = elapsed_secs / period_secs;
    if elapsed_periods == 0 {
        return Ok((info.accrued_unclaimed, info.last_settled_at));
    }

    let elapsed_i128 = i128::from(elapsed_periods);
    let newly_earned = info
        .allowance_per_period
        .checked_mul(elapsed_i128)
        .ok_or(VaultError::Overflow)?;
    let mut total = info
        .accrued_unclaimed
        .checked_add(newly_earned)
        .ok_or(VaultError::Overflow)?;

    if carry_over_cap_periods > 0 {
        let cap_amount = info
            .allowance_per_period
            .checked_mul(i128::from(carry_over_cap_periods))
            .ok_or(VaultError::Overflow)?;
        if total > cap_amount {
            total = cap_amount;
        }
    }

    let advanced_secs = elapsed_periods
        .checked_mul(period_secs)
        .ok_or(VaultError::Overflow)?;
    let new_settled_at = info
        .last_settled_at
        .checked_add(advanced_secs)
        .ok_or(VaultError::Overflow)?;

    Ok((total, new_settled_at))
}

/// Computes available (un-earmarked) vault balance.
pub fn available_balance(balance: i128, earmarked_balance: i128) -> Result<i128, VaultError> {
    balance
        .checked_sub(earmarked_balance)
        .ok_or(VaultError::InsufficientBalance)
}
