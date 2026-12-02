use anyhow::{Context, Result, ensure};
use rusty_discord_bot::integrations::credentials::CredentialCrypto;
use serde_json::{Map, Value};
use sqlx::{Row, mysql::MySqlRow};

pub(crate) type Record = Map<String, Value>;

#[derive(Clone, Copy)]
enum Kind {
    Snowflake,
    OptionalSnowflake,
    Text,
    OptionalText,
    Bigint,
    Integer,
    OptionalInteger,
    TinyUnsigned,
    Date,
    Timestamp,
    OptionalTimestamp,
    Credential,
}
use Kind::*;

#[derive(Clone, Copy)]
pub(crate) struct Dataset {
    pub source: &'static str,
    pub target: &'static str,
    pub query: &'static str,
    pub keys: &'static [&'static str],
    fields: &'static [(&'static str, Kind)],
}

pub(crate) const DATASETS: &[Dataset] = &[
    Dataset {
        source: "guilds",
        target: "guilds",
        query: "SELECT CAST(guild_id AS CHAR) AS guild_id, name, command_prefix, locale,
                       CAST(premium_tier AS CHAR) AS premium_tier,
                       CAST(created_at AS CHAR) AS created_at, CAST(updated_at AS CHAR) AS updated_at
                FROM guilds ORDER BY guild_id LIMIT ? OFFSET ?",
        keys: &["guild_id"],
        fields: &[
            ("guild_id", Snowflake),
            ("name", OptionalText),
            ("command_prefix", OptionalText),
            ("locale", Text),
            ("premium_tier", TinyUnsigned),
            ("created_at", Timestamp),
            ("updated_at", Timestamp),
        ],
    },
    Dataset {
        source: "member_xp",
        target: "member_xp_details",
        query: "SELECT CAST(guild_id AS CHAR) AS guild_id, CAST(user_id AS CHAR) AS user_id,
                       CAST(text_xp AS CHAR) AS text_xp, CAST(voice_xp AS CHAR) AS voice_xp,
                       CAST(level AS CHAR) AS level, CAST(message_count AS CHAR) AS message_count,
                       CAST(voice_seconds AS CHAR) AS voice_seconds,
                       CAST(last_xp_at AS CHAR) AS last_xp_at, CAST(updated_at AS CHAR) AS updated_at
                FROM member_xp ORDER BY guild_id, user_id LIMIT ? OFFSET ?",
        keys: &["guild_id", "user_id"],
        fields: &[
            ("guild_id", Snowflake),
            ("user_id", Snowflake),
            ("text_xp", Bigint),
            ("voice_xp", Bigint),
            ("level", Integer),
            ("message_count", Bigint),
            ("voice_seconds", Bigint),
            ("last_xp_at", OptionalTimestamp),
            ("updated_at", Timestamp),
        ],
    },
    Dataset {
        source: "member_xp",
        target: "member_progress",
        query: "SELECT CAST(guild_id AS CHAR) AS guild_id, CAST(user_id AS CHAR) AS user_id,
                       CAST(CAST(text_xp AS DECIMAL(20,0)) + voice_xp AS CHAR) AS xp,
                       CAST(level AS CHAR) AS level, CAST(message_count AS CHAR) AS messages,
                       CAST(last_xp_at AS CHAR) AS last_xp_at, CAST(updated_at AS CHAR) AS updated_at
                FROM member_xp ORDER BY guild_id, user_id LIMIT ? OFFSET ?",
        keys: &["guild_id", "user_id"],
        fields: &[
            ("guild_id", Snowflake),
            ("user_id", Snowflake),
            ("xp", Bigint),
            ("level", Integer),
            ("messages", Bigint),
            ("last_xp_at", OptionalTimestamp),
            ("updated_at", Timestamp),
        ],
    },
    Dataset {
        source: "member_xp_snapshots",
        target: "member_xp_snapshots",
        query:
            "SELECT CAST(guild_id AS CHAR) AS guild_id, CAST(user_id AS CHAR) AS user_id,
                       CAST(snapshot_date AS CHAR) AS snapshot_date,
                       CAST(text_xp AS CHAR) AS text_xp, CAST(voice_xp AS CHAR) AS voice_xp,
                       CAST(NULL AS CHAR) AS level, CAST(message_count AS CHAR) AS message_count,
                       CAST(voice_seconds AS CHAR) AS voice_seconds
                FROM member_xp_snapshots ORDER BY guild_id, snapshot_date, user_id LIMIT ? OFFSET ?",
        keys: &["guild_id", "snapshot_date", "user_id"],
        fields: &[
            ("guild_id", Snowflake),
            ("user_id", Snowflake),
            ("snapshot_date", Date),
            ("text_xp", Bigint),
            ("voice_xp", Bigint),
            ("level", OptionalInteger),
            ("message_count", Bigint),
            ("voice_seconds", Bigint),
        ],
    },
    Dataset {
        source: "webhook_registry",
        target: "webhook_registry",
        query: "SELECT CAST(guild_id AS CHAR) AS guild_id, CAST(webhook_id AS CHAR) AS webhook_id,
                       CAST(channel_id AS CHAR) AS channel_id, name, CAST(token AS BINARY) AS token,
                       CAST(created_by AS CHAR) AS created_by_user_id,
                       CAST(created_at AS CHAR) AS created_at, CAST(updated_at AS CHAR) AS updated_at
                FROM webhook_registry ORDER BY guild_id, webhook_id LIMIT ? OFFSET ?",
        keys: &["guild_id", "webhook_id"],
        fields: &[
            ("guild_id", Snowflake),
            ("webhook_id", Snowflake),
            ("channel_id", Snowflake),
            ("name", Text),
            ("token", Credential),
            ("created_by_user_id", OptionalSnowflake),
            ("created_at", Timestamp),
            ("updated_at", Timestamp),
        ],
    },
];

pub(crate) struct DeferredSource {
    pub table: &'static str,
    pub count: &'static str,
    pub reason: &'static str,
    pub optional: bool,
}

pub(crate) const DEFERRED_SOURCES: &[DeferredSource] = &[
    DeferredSource {
        table: "scheduled_tasks",
        count: "SELECT COUNT(*) FROM scheduled_tasks WHERE completed_at IS NULL AND failed_at IS NULL",
        reason: "pending jobs need guild and subject attribution",
        optional: false,
    },
    DeferredSource {
        table: "pob_poe_oauth_tokens",
        count: "SELECT COUNT(*) FROM pob_poe_oauth_tokens",
        reason: "global encrypted credentials need an approved destination scope",
        optional: true,
    },
    DeferredSource {
        table: "tickets",
        count: "SELECT COUNT(*) FROM tickets WHERE transcript_path IS NOT NULL AND CHAR_LENGTH(transcript_path) > 0",
        reason: "transcript references need a safe file importer and ticket mapping",
        optional: false,
    },
];

impl Dataset {
    pub fn decode_source(self, row: &MySqlRow) -> Result<Record> {
        let mut record = Record::new();
        for &(name, kind) in self.fields {
            let value = match kind {
                Credential => row
                    .try_get::<Option<Vec<u8>>, _>(name)
                    .map_err(|_| bad_field(name))?
                    .map(String::from_utf8)
                    .transpose()
                    .map_err(|_| bad_field(name))?,
                _ => row
                    .try_get::<Option<String>, _>(name)
                    .map_err(|_| bad_field(name))?,
            };
            let value = normalize_source(value, kind).map_err(|_| bad_field(name))?;
            record.insert(name.to_owned(), value);
        }
        Ok(record)
    }

    pub fn key(self, record: &Record) -> Result<Vec<Value>> {
        self.keys
            .iter()
            .map(|name| record.get(*name).cloned().context("missing key field"))
            .collect()
    }

    pub fn upsert_sql(self) -> String {
        let table = self.target;
        let columns = self
            .fields
            .iter()
            .map(|(name, _)| *name)
            .collect::<Vec<_>>()
            .join(", ");
        let keys = self.keys.join(", ");
        let updates = self
            .fields
            .iter()
            .filter(|(name, _)| !self.keys.contains(name))
            .map(|(name, _)| format!("{name} = EXCLUDED.{name}"))
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "INSERT INTO public.{table} ({columns})
             SELECT {columns} FROM jsonb_populate_recordset(NULL::public.{table}, $1)
             ON CONFLICT ({keys}) DO UPDATE SET {updates}"
        )
    }

    pub fn select_sql(self) -> String {
        let table = self.target;
        let projection = self
            .fields
            .iter()
            .map(|(name, _)| format!("t.{name}"))
            .collect::<Vec<_>>()
            .join(", ");
        let matches = self
            .keys
            .iter()
            .map(|key| format!("t.{key} = k.{key}"))
            .collect::<Vec<_>>()
            .join(" AND ");
        format!(
            "SELECT to_jsonb(projected) FROM (
                 SELECT {projection} FROM public.{table} AS t
                 JOIN jsonb_populate_recordset(NULL::public.{table}, $1) AS k ON {matches}
             ) AS projected"
        )
    }

    pub fn key_record(self, row: &Record) -> Record {
        self.keys
            .iter()
            .map(|name| ((*name).to_owned(), row[*name].clone()))
            .collect()
    }

    pub fn encrypt(self, row: Record, crypto: &CredentialCrypto) -> Result<Record> {
        self.map_credentials(row, |guild, entity, id, field, value| {
            crypto
                .encrypt_field(guild, entity, id, field, value)
                .map_err(|_| bad_field(field))
        })
    }

    pub fn decode_target(self, mut row: Record, crypto: &CredentialCrypto) -> Result<Record> {
        for &(field, kind) in self.fields {
            if matches!(kind, Timestamp | OptionalTimestamp) && !row[field].is_null() {
                let timestamp = row[field]
                    .as_str()
                    .context("invalid target timestamp")?
                    .parse::<jiff::Timestamp>()
                    .map_err(|_| bad_field(field))?;
                row.insert(field.to_owned(), Value::String(timestamp.to_string()));
            }
        }
        self.map_credentials(row, |guild, entity, id, field, value| {
            ensure!(
                CredentialCrypto::is_encrypted(value),
                "target credential is not encrypted"
            );
            crypto
                .decrypt_field(guild, entity, id, field, value)
                .map_err(|_| bad_field(field))
        })
    }

    fn map_credentials(
        self,
        mut row: Record,
        transform: impl Fn(&str, &str, &str, &'static str, &str) -> Result<String>,
    ) -> Result<Record> {
        for &(field, kind) in self.fields {
            if !matches!(kind, Credential) || row[field].is_null() {
                continue;
            }
            let guild = row["guild_id"]
                .as_str()
                .context("invalid credential scope")?;
            let id = row["webhook_id"]
                .as_str()
                .context("invalid credential owner")?;
            let value = row[field].as_str().context("invalid credential field")?;
            let ciphertext = transform(guild, self.target, id, field, value)?;
            row.insert(field.to_owned(), Value::String(ciphertext));
        }
        Ok(row)
    }
}

fn bad_field(field: &str) -> anyhow::Error {
    anyhow::anyhow!("invalid field {field}")
}

fn normalize_source(value: Option<String>, kind: Kind) -> Result<Value> {
    let optional = matches!(
        kind,
        OptionalText | OptionalSnowflake | OptionalInteger | OptionalTimestamp
    );
    let Some(value) = value else {
        ensure!(optional, "required field is missing");
        return Ok(Value::Null);
    };
    ensure!(!value.contains('\0'), "NUL byte is unsupported");
    match kind {
        Snowflake | OptionalSnowflake => {
            ensure!(
                (15..=22).contains(&value.len())
                    && value.bytes().all(|byte| byte.is_ascii_digit())
                    && value.parse::<u64>().is_ok_and(|id| id > 0),
                "invalid snowflake"
            );
            Ok(Value::String(value))
        }
        Bigint => {
            let number: i64 = value.parse()?;
            ensure!(number >= 0, "negative counter");
            Ok(Value::from(number))
        }
        Integer | OptionalInteger => {
            let number: i32 = value.parse()?;
            ensure!(number >= 0, "negative counter");
            Ok(Value::from(number))
        }
        TinyUnsigned => Ok(Value::from(value.parse::<u8>()?)),
        Date => Ok(Value::String(
            value.parse::<jiff::civil::Date>()?.to_string(),
        )),
        Timestamp | OptionalTimestamp => {
            if optional && value.starts_with("0000-00-00") {
                return Ok(Value::Null);
            }
            let utc = format!("{}Z", value.replacen(' ', "T", 1));
            Ok(Value::String(utc.parse::<jiff::Timestamp>()?.to_string()))
        }
        Credential => {
            ensure!(
                !value.is_empty() && !value.starts_with("enc:"),
                "unsupported source credential"
            );
            Ok(Value::String(value))
        }
        Text | OptionalText => Ok(Value::String(value)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_unsigned_snowflakes_and_rejects_bad_source_data() {
        let snowflake = u64::MAX.to_string();
        assert_eq!(
            normalize_source(Some(snowflake.clone()), Snowflake).unwrap(),
            snowflake
        );
        assert!(normalize_source(Some("99999999999999999999".into()), Snowflake).is_err());
        assert_eq!(
            normalize_source(None, OptionalSnowflake).unwrap(),
            Value::Null
        );
        assert_eq!(normalize_source(None, OptionalText).unwrap(), Value::Null);
        assert_eq!(
            normalize_source(None, OptionalInteger).unwrap(),
            Value::Null
        );
        assert!(normalize_source(None, Integer).is_err());
        assert!(normalize_source(Some("-1".into()), Bigint).is_err());
        assert!(normalize_source(Some("2147483648".into()), Integer).is_err());
        assert!(normalize_source(Some("256".into()), TinyUnsigned).is_err());
        assert!(normalize_source(Some("enc:legacy".into()), Credential).is_err());
        assert_eq!(
            normalize_source(Some("0000-00-00 00:00:00".into()), OptionalTimestamp).unwrap(),
            Value::Null
        );
        assert!(normalize_source(Some("0000-00-00 00:00:00".into()), Timestamp).is_err());
    }
}
