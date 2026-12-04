use std::collections::BTreeMap;

use jiff::civil::Date;
use jiff_sqlx::ToSqlx;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{AssertSqlSafe, Postgres, Transaction};

use crate::privacy::{NoctisPrivacy, PRIVACY_DATASETS};

use super::{Storage, validate_snowflake};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberXpSnapshot {
    pub snapshot_date: Date,
    pub text_xp: i64,
    pub voice_xp: i64,
    pub level: Option<i32>,
    pub message_count: i64,
    pub voice_seconds: i64,
}

pub type NoctisUserData = BTreeMap<&'static str, Vec<Value>>;

impl Storage {
    pub async fn upsert_member_xp_snapshot(
        &self,
        guild_id: &str,
        user_id: &str,
        snapshot: MemberXpSnapshot,
    ) -> anyhow::Result<()> {
        validate_snowflake("guild_id", guild_id)?;
        validate_snowflake("user_id", user_id)?;
        anyhow::ensure!(
            snapshot.text_xp >= 0
                && snapshot.voice_xp >= 0
                && snapshot.level.is_none_or(|level| level >= 0)
                && snapshot.message_count >= 0
                && snapshot.voice_seconds >= 0,
            "XP snapshot counters must be nonnegative"
        );

        match self {
            Self::Memory(store) => {
                let key = (
                    guild_id.to_owned(),
                    user_id.to_owned(),
                    snapshot.snapshot_date,
                );
                store.noctis_xp_snapshots.insert(key, snapshot);
            }
            Self::Postgres(store) => {
                sqlx::query(
                    "INSERT INTO member_xp_snapshots
                         (guild_id, user_id, snapshot_date, text_xp, voice_xp,
                          level, message_count, voice_seconds)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
                     ON CONFLICT (guild_id, snapshot_date, user_id) DO UPDATE SET
                         text_xp = EXCLUDED.text_xp, voice_xp = EXCLUDED.voice_xp,
                         level = EXCLUDED.level, message_count = EXCLUDED.message_count,
                         voice_seconds = EXCLUDED.voice_seconds",
                )
                .bind(guild_id)
                .bind(user_id)
                .bind(snapshot.snapshot_date.to_sqlx())
                .bind(snapshot.text_xp)
                .bind(snapshot.voice_xp)
                .bind(snapshot.level)
                .bind(snapshot.message_count)
                .bind(snapshot.voice_seconds)
                .execute(store.pool())
                .await?;
            }
        }
        Ok(())
    }

    /// Export the allowlisted metadata for each Noctis dataset in one guild.
    ///
    /// Free-form content, provider credentials and other subjects' identifiers
    /// are excluded. This method is intended for the authenticated privacy route.
    pub async fn export_noctis_user_data(
        &self,
        guild_id: &str,
        user_id: &str,
    ) -> anyhow::Result<NoctisUserData> {
        let mut export = NoctisUserData::new();
        match self {
            Self::Memory(store) => {
                for (table, _) in privacy_rules(false) {
                    export.insert(table, Vec::new());
                }
                let mut snapshots: Vec<_> = store
                    .noctis_xp_snapshots
                    .iter()
                    .filter(|entry| entry.key().0 == guild_id && entry.key().1 == user_id)
                    .map(|entry| entry.value().clone())
                    .collect();
                snapshots.sort_unstable_by_key(|snapshot| snapshot.snapshot_date);
                let snapshots = snapshots
                    .into_iter()
                    .map(serde_json::to_value)
                    .collect::<Result<Vec<_>, _>>()?;
                export.insert("member_xp_snapshots", snapshots);
                let (balances, ledger) = store.export_bank(guild_id, user_id)?;
                export.insert("economy_bank_balances", balances);
                export.insert("economy_ledger", ledger);
                let mut links: Vec<_> = store
                    .list_linked_accounts(guild_id, user_id)
                    .into_iter()
                    .filter(|link| {
                        matches!(link.provider.as_str(), "poe_account" | "poe_ninja")
                            && link.is_self_reported()
                    })
                    .collect();
                links.sort_unstable_by(|a, b| a.provider.cmp(&b.provider));
                export.insert(
                    "linked_accounts",
                    links
                        .into_iter()
                        .map(|link| {
                            serde_json::json!({
                                "provider": link.provider,
                                "provider_subject": link.provider_subject,
                            })
                        })
                        .collect(),
                );
            }
            Self::Postgres(store) => {
                let mut tx = store.pool().begin().await?;
                sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
                    .execute(&mut *tx)
                    .await?;
                for (table, rule) in privacy_rules(false) {
                    let columns = rule.export_fields.join(", ");
                    let subjects =
                        subject_predicate(rule.delete_fields.iter().chain(rule.clear_fields));
                    let filter = match table {
                        "archived_messages" | "noctis_guild_message_cache" => {
                            "(expires_at IS NULL OR expires_at > NOW())"
                        }
                        "archived_attachments" => {
                            "(expires_at IS NULL OR expires_at > NOW())
                             AND EXISTS (SELECT 1 FROM public.archived_messages parent
                                 WHERE parent.guild_id = archived_attachments.guild_id
                                   AND parent.message_id = archived_attachments.message_id
                                   AND parent.author_user_id = archived_attachments.author_user_id
                                   AND (parent.expires_at IS NULL OR parent.expires_at > NOW()))"
                        }
                        _ => rule.filter,
                    };
                    let sql = format!(
                        "SELECT to_jsonb(projected) FROM (
                             SELECT {columns} FROM {table}
                             WHERE guild_id = $1 AND {filter} AND ({subjects})
                             ORDER BY {columns}
                         ) AS projected"
                    );
                    let rows = sqlx::query_scalar(AssertSqlSafe(sql))
                        .bind(guild_id)
                        .bind(user_id)
                        .fetch_all(&mut *tx)
                        .await?;
                    export.insert(table, rows);
                }
                tx.commit().await?;
            }
        }
        Ok(export)
    }
}

pub(super) async fn erase_noctis_user_data(
    tx: &mut Transaction<'_, Postgres>,
    guild_id: &str,
    user_id: &str,
) -> anyhow::Result<usize> {
    let mut affected = 0;
    for (table, rule) in privacy_rules(false) {
        let filter = rule.filter;
        if !rule.delete_fields.is_empty() {
            let subjects = subject_predicate(rule.delete_fields.iter());
            let sql =
                format!("DELETE FROM {table} WHERE guild_id = $1 AND {filter} AND ({subjects})");
            affected += sqlx::query(AssertSqlSafe(sql))
                .bind(guild_id)
                .bind(user_id)
                .execute(&mut **tx)
                .await?
                .rows_affected() as usize;
        }
        if !rule.clear_fields.is_empty() {
            let subjects = subject_predicate(rule.clear_fields.iter());
            let assignments = rule
                .clear_fields
                .iter()
                .map(|field| format!("{field} = NULLIF({field}, $2)"))
                .collect::<Vec<_>>()
                .join(", ");
            let sql = format!(
                "UPDATE {table} SET {assignments} WHERE guild_id = $1 AND {filter} AND ({subjects})"
            );
            affected += sqlx::query(AssertSqlSafe(sql))
                .bind(guild_id)
                .bind(user_id)
                .execute(&mut **tx)
                .await?
                .rows_affected() as usize;
        }
    }
    Ok(affected)
}

// SQL identifiers, clauses and projections come only from the static registry.
pub(super) fn privacy_rules(
    global: bool,
) -> impl Iterator<Item = (&'static str, &'static NoctisPrivacy)> {
    PRIVACY_DATASETS.iter().filter_map(move |dataset| {
        dataset
            .noctis
            .as_ref()
            .filter(|rule| rule.global == global)
            .map(|rule| (dataset.storage_table, rule))
    })
}

fn subject_predicate<'a>(fields: impl Iterator<Item = &'a &'static str>) -> String {
    fields
        .map(|field| format!("{field} = $2"))
        .collect::<Vec<_>>()
        .join(" OR ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::MemoryStore;

    #[tokio::test]
    async fn memory_snapshot_upsert_exports_and_erases_only_the_requested_guild() {
        let store = Storage::Memory(MemoryStore::default());
        let guild = u64::MAX.to_string();
        let other_guild = (u64::MAX - 1).to_string();
        let user = (u64::MAX - 2).to_string();
        let mut snapshot = MemberXpSnapshot {
            snapshot_date: "2025-01-02".parse().unwrap(),
            text_xp: 7,
            voice_xp: 2,
            level: None,
            message_count: 3,
            voice_seconds: 45,
        };
        store
            .upsert_member_xp_snapshot(&guild, &user, snapshot.clone())
            .await
            .unwrap();
        store
            .upsert_member_xp_snapshot(&other_guild, &user, snapshot.clone())
            .await
            .unwrap();
        snapshot.text_xp = 11;
        store
            .upsert_member_xp_snapshot(&guild, &user, snapshot.clone())
            .await
            .unwrap();

        let export = store.export_noctis_user_data(&guild, &user).await.unwrap();
        assert_eq!(
            export["member_xp_snapshots"],
            [serde_json::to_value(snapshot).unwrap()]
        );
        store.erase_guild_user_data(&guild, &user).await.unwrap();
        assert!(
            store.export_noctis_user_data(&guild, &user).await.unwrap()["member_xp_snapshots"]
                .is_empty()
        );
        assert_eq!(
            store
                .export_noctis_user_data(&other_guild, &user)
                .await
                .unwrap()["member_xp_snapshots"]
                .len(),
            1
        );
    }
}
