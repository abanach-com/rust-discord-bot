use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};

use super::{HashMap, MemberKey, MemberProgress, MemoryStore, MutexGuard, PoisonError, Timestamp};
use crate::storage::noctis_economy::{BankMove, calculate_bank_move};

#[derive(Default)]
pub(super) struct MemoryBank {
    accounts: HashMap<MemberKey, BankAccount>,
    last_id: i64,
}

struct BankAccount {
    balance: i64,
    updated_at: Timestamp,
    ledger: Vec<LedgerEntry>,
}

#[derive(Serialize)]
struct LedgerEntry {
    legacy_id: i64,
    wallet_delta: i64,
    bank_delta: i64,
    kind: &'static str,
    created_at: Timestamp,
}

impl MemoryBank {
    // Called while the caller holds the same progression lock as move_bank.
    pub(super) fn erase_account(&mut self, key: &MemberKey) -> usize {
        self.accounts
            .remove(key)
            .map_or(0, |account| 1 + account.ledger.len())
    }
}

impl MemoryStore {
    // Take this lock only under progression_guard, which also protects wallet writes.
    pub(super) fn bank_guard(&self) -> MutexGuard<'_, MemoryBank> {
        self.bank.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(in crate::storage) fn move_bank(
        &self,
        guild: &str,
        user: &str,
        deposit: bool,
        requested: Option<i64>,
    ) -> Result<BankMove> {
        ensure!(
            !self.is_progression_failure_injected(),
            "simulated progression failure"
        );
        let _guard = self.progression_guard();
        let key = (guild.to_owned(), user.to_owned());
        let now = Timestamp::now();
        let mut profile = self.progression.get(&key).map_or_else(
            || MemberProgress::empty(guild, user, now),
            |entry| entry.value().clone(),
        );
        let mut bank_state = self.bank_guard();
        let bank = bank_state
            .accounts
            .get(&key)
            .map_or(0, |entry| entry.balance);
        let outcome = calculate_bank_move(profile.coins, bank, deposit, requested)?;
        let BankMove::Applied { wallet, bank, .. } = outcome else {
            return Ok(outcome);
        };
        let wallet_delta = wallet - profile.coins;
        let ledger_id = bank_state
            .last_id
            .checked_add(1)
            .context("bank ledger ID limit reached")?;
        bank_state.last_id = ledger_id;

        let account = bank_state
            .accounts
            .entry(key)
            .or_insert_with(|| BankAccount {
                balance: 0,
                updated_at: now,
                ledger: Vec::new(),
            });
        account.balance = bank;
        account.updated_at = now;
        account.ledger.push(LedgerEntry {
            legacy_id: -ledger_id,
            wallet_delta,
            bank_delta: -wallet_delta,
            kind: if deposit { "deposit" } else { "withdraw" },
            created_at: now,
        });
        profile.coins = wallet;
        profile.updated_at = now;
        self.store_profile(profile);
        Ok(outcome)
    }

    pub(in crate::storage) fn wallet_and_bank(
        &self,
        guild: &str,
        user: &str,
    ) -> Result<(i64, i64)> {
        ensure!(
            !self.is_progression_failure_injected(),
            "simulated progression failure"
        );
        let _guard = self.progression_guard();
        let key = (guild.to_owned(), user.to_owned());
        let wallet = self.progression.get(&key).map_or(0, |entry| entry.coins);
        let bank = self
            .bank_guard()
            .accounts
            .get(&key)
            .map_or(0, |entry| entry.balance);
        Ok((wallet, bank))
    }

    pub(in crate::storage) fn export_bank(
        &self,
        guild: &str,
        user: &str,
    ) -> Result<(Vec<Value>, Vec<Value>)> {
        let _guard = self.progression_guard();
        let key = (guild.to_owned(), user.to_owned());
        let bank_state = self.bank_guard();
        let Some(account) = bank_state.accounts.get(&key) else {
            return Ok((Vec::new(), Vec::new()));
        };
        let balance = json!({"balance": account.balance, "updated_at": account.updated_at});
        // The PostgreSQL privacy projection sorts by legacy_id ascending.
        let ledger = account
            .ledger
            .iter()
            .rev()
            .map(serde_json::to_value)
            .collect::<Result<Vec<_>, _>>()?;
        Ok((vec![balance], ledger))
    }
}
