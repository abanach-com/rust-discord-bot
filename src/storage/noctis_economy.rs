use anyhow::{Context, Result, ensure};
use jiff::SignedDuration;
use sqlx::{PgPool, Postgres, Transaction};

use crate::datetime::Timestamp;

use super::Storage;

pub(crate) enum BankMove {
    Applied { amount: i64, wallet: i64, bank: i64 },
    Insufficient { available: i64 },
}

pub(super) fn calculate_bank_move(
    wallet: i64,
    bank: i64,
    deposit: bool,
    requested: Option<i64>,
) -> Result<BankMove> {
    let available = if deposit { wallet } else { bank };
    let amount = requested.unwrap_or(available);
    if amount == 0 || amount > available {
        return Ok(BankMove::Insufficient { available });
    }
    let wallet_delta = if deposit { -amount } else { amount };
    Ok(BankMove::Applied {
        amount,
        wallet: wallet
            .checked_add(wallet_delta)
            .context("wallet balance limit reached")?,
        bank: bank
            .checked_sub(wallet_delta)
            .context("bank balance limit reached")?,
    })
}

impl Storage {
    pub(crate) async fn move_bank(
        &self,
        guild: &str,
        user: &str,
        deposit: bool,
        requested: Option<i64>,
    ) -> Result<BankMove> {
        ensure!(
            requested.is_none_or(|amount| (1..=1_000_000_000_000).contains(&amount)),
            "invalid bank amount"
        );
        match self {
            Self::Memory(store) => store.move_bank(guild, user, deposit, requested),
            Self::Postgres(store) => move_bank(store.pool(), guild, user, deposit, requested).await,
        }
    }

    pub(crate) async fn wallet_and_bank(&self, guild: &str, user: &str) -> Result<(i64, i64)> {
        match self {
            Self::Memory(store) => store.wallet_and_bank(guild, user),
            Self::Postgres(store) => wallet_and_bank(store.pool(), guild, user).await,
        }
    }
}

async fn lock_wallet(tx: &mut Transaction<'_, Postgres>, guild: &str, user: &str) -> Result<i64> {
    sqlx::query(
        "INSERT INTO member_progress (guild_id, user_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
    )
    .bind(guild)
    .bind(user)
    .execute(&mut **tx)
    .await?;
    Ok(sqlx::query_scalar(
        "SELECT coins FROM member_progress WHERE guild_id = $1 AND user_id = $2 FOR UPDATE",
    )
    .bind(guild)
    .bind(user)
    .fetch_one(&mut **tx)
    .await?)
}

async fn move_bank(
    pool: &PgPool,
    guild: &str,
    user: &str,
    deposit: bool,
    requested: Option<i64>,
) -> Result<BankMove> {
    let mut tx = pool.begin().await?;
    let wallet = lock_wallet(&mut tx, guild, user).await?;
    sqlx::query(
        "INSERT INTO economy_bank_balances (guild_id, user_id, balance)
         VALUES ($1, $2, 0) ON CONFLICT DO NOTHING",
    )
    .bind(guild)
    .bind(user)
    .execute(&mut *tx)
    .await?;
    let bank: i64 = sqlx::query_scalar(
        "SELECT balance FROM economy_bank_balances WHERE guild_id = $1 AND user_id = $2 FOR UPDATE",
    )
    .bind(guild)
    .bind(user)
    .fetch_one(&mut *tx)
    .await?;
    let outcome = calculate_bank_move(wallet, bank, deposit, requested)?;
    let BankMove::Applied {
        wallet: updated_wallet,
        bank: updated_bank,
        ..
    } = outcome
    else {
        return Ok(outcome);
    };
    let wallet_delta = updated_wallet - wallet;
    sqlx::query("UPDATE member_progress SET coins = $3, updated_at = NOW() WHERE guild_id = $1 AND user_id = $2")
        .bind(guild).bind(user).bind(updated_wallet).execute(&mut *tx).await?;
    sqlx::query("UPDATE economy_bank_balances SET balance = $3, updated_at = NOW() WHERE guild_id = $1 AND user_id = $2")
        .bind(guild).bind(user).bind(updated_bank).execute(&mut *tx).await?;
    sqlx::query(
        "INSERT INTO economy_ledger (guild_id, user_id, legacy_id, wallet_delta, bank_delta, kind)
         VALUES ($1, $2, -nextval('noctis_community_runtime_id'), $3, -$3, $4)",
    )
    .bind(guild)
    .bind(user)
    .bind(wallet_delta)
    .bind(if deposit { "deposit" } else { "withdraw" })
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(outcome)
}

async fn wallet_and_bank(pool: &PgPool, guild: &str, user: &str) -> Result<(i64, i64)> {
    Ok(sqlx::query_as(
        "SELECT
             COALESCE((SELECT coins FROM member_progress WHERE guild_id = $1 AND user_id = $2), 0),
             COALESCE((SELECT balance FROM economy_bank_balances WHERE guild_id = $1 AND user_id = $2), 0)",
    )
    .bind(guild)
    .bind(user)
    .fetch_one(pool)
    .await?)
}

pub(crate) enum ReputationGive {
    Granted(i64),
    Cooldown(Timestamp),
    SameAccount,
}

#[derive(sqlx::FromRow)]
pub(crate) struct ReputationEntry {
    pub giver_user_id: String,
    pub reason: Option<String>,
    pub created_at: Timestamp,
}

pub(crate) async fn give_reputation(
    pool: &PgPool,
    guild: &str,
    giver: &str,
    recipient: &str,
    amount: i64,
    cooldown: u32,
    reason: Option<&str>,
) -> Result<ReputationGive> {
    ensure!(
        (1..=100).contains(&amount) && cooldown <= 604_800,
        "invalid reputation award"
    );
    if giver == recipient {
        return Ok(ReputationGive::SameAccount);
    }
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("noctis:rep:{guild}:{giver}:{recipient}"))
        .execute(&mut *tx)
        .await?;
    let now = Timestamp::now();
    let last: Option<Timestamp> = sqlx::query_scalar(
        "SELECT MAX(created_at) FROM reputation_events
         WHERE guild_id = $1 AND giver_user_id = $2 AND recipient_user_id = $3",
    )
    .bind(guild)
    .bind(giver)
    .bind(recipient)
    .fetch_one(&mut *tx)
    .await?;
    if let Some(next) = last.map(|at| at + SignedDuration::from_secs(i64::from(cooldown)))
        && now < next
    {
        return Ok(ReputationGive::Cooldown(next));
    }

    let total: i64 = sqlx::query_scalar(
        "INSERT INTO member_progress (guild_id, user_id, reputation) VALUES ($1, $2, $3)
         ON CONFLICT (guild_id, user_id) DO UPDATE SET
             reputation = member_progress.reputation + EXCLUDED.reputation, updated_at = NOW()
         RETURNING reputation",
    )
    .bind(guild)
    .bind(recipient)
    .bind(amount)
    .fetch_one(&mut *tx)
    .await?;
    // The row projection accepts both the original M-03 schema and the
    // widened 0080 contract, where the reason is retained.
    sqlx::query(
        "INSERT INTO reputation_events
         SELECT entry.* FROM jsonb_populate_record(NULL::reputation_events,
           jsonb_build_object('guild_id', $1::TEXT, 'giver_user_id', $2::TEXT,
                              'recipient_user_id', $3::TEXT, 'amount', $4::BIGINT, 'reason', $5::TEXT,
                              'legacy_id', -nextval('noctis_community_runtime_id'), 'created_at', NOW())
         ) AS entry",
    )
    .bind(guild).bind(giver).bind(recipient).bind(amount)
    .bind(reason.map(|text| text.chars().filter(|ch| !ch.is_control()).take(200).collect::<String>()))
    .execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(ReputationGive::Granted(total))
}

pub(crate) async fn reputation_history(
    pool: &PgPool,
    guild: &str,
    user: &str,
) -> Result<Vec<ReputationEntry>> {
    Ok(sqlx::query_as(
        "SELECT giver_user_id, to_jsonb(e)->>'reason' AS reason, created_at
         FROM reputation_events e WHERE guild_id = $1 AND recipient_user_id = $2
         ORDER BY created_at DESC, legacy_id DESC LIMIT 10",
    )
    .bind(guild)
    .bind(user)
    .fetch_all(pool)
    .await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "requires the isolated M-05 PostgreSQL fixture"]
    async fn database_bank_serializes_withdrawals_and_preserves_coins_and_ledger() {
        let pool = crate::discord::noctis_community::test_pool().await;
        sqlx::query("INSERT INTO member_progress (guild_id, user_id, coins) VALUES ('5110', '21', 100), ('5111', '21', 20)")
            .execute(&pool).await.unwrap();
        assert!(matches!(
            move_bank(&pool, "5110", "21", true, None).await.unwrap(),
            BankMove::Applied {
                amount: 100,
                wallet: 0,
                bank: 100
            }
        ));
        let (first, second) = tokio::join!(
            move_bank(&pool, "5110", "21", false, Some(80)),
            move_bank(&pool, "5110", "21", false, Some(80))
        );
        let outcomes = [first.unwrap(), second.unwrap()];
        assert_eq!(
            outcomes
                .iter()
                .filter(|outcome| matches!(
                    outcome,
                    BankMove::Applied {
                        amount: 80,
                        wallet: 80,
                        bank: 20
                    }
                ))
                .count(),
            1
        );
        assert_eq!(
            outcomes
                .iter()
                .filter(|outcome| matches!(outcome, BankMove::Insufficient { available: 20 }))
                .count(),
            1
        );
        assert_eq!(wallet_and_bank(&pool, "5111", "21").await.unwrap(), (20, 0));
        let ledger: Vec<(i64, i64, String)> = sqlx::query_as(
            "SELECT wallet_delta, bank_delta, kind FROM economy_ledger WHERE guild_id = '5110' ORDER BY legacy_id DESC",
        ).fetch_all(&pool).await.unwrap();
        assert_eq!(
            ledger,
            [(-100, 100, "deposit".into()), (80, -80, "withdraw".into())]
        );
    }

    #[tokio::test]
    #[ignore = "requires the isolated M-05 PostgreSQL fixture"]
    async fn database_reputation_is_pair_scoped_and_history_retains_reason() {
        let pool = crate::discord::noctis_community::test_pool().await;
        let (first, second) = tokio::join!(
            give_reputation(&pool, "5112", "21", "22", 2, 3600, Some("Helped")),
            give_reputation(&pool, "5112", "21", "22", 2, 3600, Some("Helped"))
        );
        let results = [first.unwrap(), second.unwrap()];
        assert_eq!(
            results
                .iter()
                .filter(|outcome| matches!(outcome, ReputationGive::Granted(2)))
                .count(),
            1
        );
        assert_eq!(
            results
                .iter()
                .filter(|outcome| matches!(outcome, ReputationGive::Cooldown(_)))
                .count(),
            1
        );
        assert!(matches!(
            give_reputation(&pool, "5112", "21", "23", 2, 3600, None)
                .await
                .unwrap(),
            ReputationGive::Granted(2)
        ));
        assert!(matches!(
            give_reputation(&pool, "5112", "21", "21", 2, 3600, None)
                .await
                .unwrap(),
            ReputationGive::SameAccount
        ));
        let history = reputation_history(&pool, "5112", "22").await.unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].reason.as_deref(), Some("Helped"));
        assert!(
            reputation_history(&pool, "5113", "22")
                .await
                .unwrap()
                .is_empty()
        );
    }
}
