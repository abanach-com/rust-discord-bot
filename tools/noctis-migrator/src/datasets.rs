use anyhow::{Context, Result, ensure};
use rusty_discord_bot::integrations::credentials::CredentialCrypto;
use serde_json::{Map, Value};
use sqlx::{Row, mysql::MySqlRow};

pub(crate) type Record = Map<String, Value>;

#[derive(Clone, Copy)]
enum Kind {
    Snowflake,
    Text,
    Bigint,
    Integer,
    Date,
    Timestamp,
    OptionalTimestamp,
    Reminder,
    Credential,
    OptionalCredential,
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
        query: "SELECT CAST(guild_id AS CHAR) AS guild_id, name, command_prefix, locale
                FROM guilds ORDER BY guild_id LIMIT ? OFFSET ?",
        keys: &["guild_id"],
        fields: &[
            ("guild_id", Snowflake),
            ("name", Text),
            ("command_prefix", Text),
            ("locale", Text),
        ],
    },
    Dataset {
        source: "member_xp",
        target: "member_xp_details",
        query: "SELECT CAST(guild_id AS CHAR) AS guild_id, CAST(user_id AS CHAR) AS user_id,
                       CAST(text_xp AS CHAR) AS text_xp, CAST(voice_xp AS CHAR) AS voice_xp,
                       CAST(level AS CHAR) AS level, CAST(message_count AS CHAR) AS message_count,
                       CAST(voice_seconds AS CHAR) AS voice_seconds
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
        ],
    },
    Dataset {
        source: "member_xp",
        target: "member_progress",
        query: "SELECT CAST(guild_id AS CHAR) AS guild_id, CAST(user_id AS CHAR) AS user_id,
                       CAST(CAST(text_xp AS DECIMAL(20,0)) + voice_xp AS CHAR) AS xp,
                       CAST(level AS CHAR) AS level, CAST(message_count AS CHAR) AS messages
                FROM member_xp ORDER BY guild_id, user_id LIMIT ? OFFSET ?",
        keys: &["guild_id", "user_id"],
        fields: &[
            ("guild_id", Snowflake),
            ("user_id", Snowflake),
            ("xp", Bigint),
            ("level", Integer),
            ("messages", Bigint),
        ],
    },
    Dataset {
        source: "member_xp_snapshots",
        target: "member_xp_snapshots",
        query:
            "SELECT CAST(guild_id AS CHAR) AS guild_id, CAST(user_id AS CHAR) AS user_id,
                       CAST(snapshot_date AS CHAR) AS snapshot_date,
                       CAST(text_xp AS CHAR) AS text_xp, CAST(voice_xp AS CHAR) AS voice_xp,
                       CAST(level AS CHAR) AS level, CAST(message_count AS CHAR) AS message_count,
                       CAST(voice_seconds AS CHAR) AS voice_seconds
                FROM member_xp_snapshots ORDER BY guild_id, snapshot_date, user_id LIMIT ? OFFSET ?",
        keys: &["guild_id", "snapshot_date", "user_id"],
        fields: &[
            ("guild_id", Snowflake),
            ("user_id", Snowflake),
            ("snapshot_date", Date),
            ("text_xp", Bigint),
            ("voice_xp", Bigint),
            ("level", Integer),
            ("message_count", Bigint),
            ("voice_seconds", Bigint),
        ],
    },
    Dataset {
        source: "scheduled_tasks",
        target: "noctis_pending_jobs",
        query: "SELECT CAST(id AS CHAR) AS legacy_id, CAST(guild_id AS CHAR) AS guild_id,
                       CAST(user_id AS CHAR) AS user_id, job_kind, CAST(run_at AS CHAR) AS run_at,
                       payload, CAST(attempts AS CHAR) AS attempts
                FROM scheduled_tasks WHERE completed_at IS NULL AND failed_at IS NULL
                ORDER BY id LIMIT ? OFFSET ?",
        keys: &["legacy_id"],
        fields: &[
            ("legacy_id", Bigint),
            ("guild_id", Snowflake),
            ("user_id", Snowflake),
            ("job_kind", Text),
            ("run_at", Timestamp),
            ("payload", Reminder),
            ("attempts", Integer),
        ],
    },
    Dataset {
        source: "webhook_registry",
        target: "webhook_registry",
        query: "SELECT CAST(guild_id AS CHAR) AS guild_id, CAST(webhook_id AS CHAR) AS webhook_id,
                       CAST(channel_id AS CHAR) AS channel_id, CAST(token AS BINARY) AS token
                FROM webhook_registry ORDER BY guild_id, webhook_id LIMIT ? OFFSET ?",
        keys: &["guild_id", "webhook_id"],
        fields: &[
            ("guild_id", Snowflake),
            ("webhook_id", Snowflake),
            ("channel_id", Snowflake),
            ("token", Credential),
        ],
    },
    Dataset {
        source: "pob_poe_oauth_tokens",
        target: "pob_poe_oauth_tokens",
        query: "SELECT CAST(guild_id AS CHAR) AS guild_id, CAST(user_id AS CHAR) AS user_id,
                       CAST(access_token AS BINARY) AS access_token,
                       CAST(refresh_token AS BINARY) AS refresh_token,
                       CAST(expires_at AS CHAR) AS expires_at
                FROM pob_poe_oauth_tokens ORDER BY guild_id, user_id LIMIT ? OFFSET ?",
        keys: &["guild_id", "user_id"],
        fields: &[
            ("guild_id", Snowflake),
            ("user_id", Snowflake),
            ("access_token", Credential),
            ("refresh_token", OptionalCredential),
            ("expires_at", OptionalTimestamp),
        ],
    },
];

impl Dataset {
    pub fn decode_source(self, row: &MySqlRow) -> Result<Record> {
        let mut record = Record::new();
        for &(name, kind) in self.fields {
            let value = match kind {
                Credential | OptionalCredential => row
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
        if self.target == "noctis_pending_jobs" {
            ensure!(
                record["job_kind"] == "reminder",
                "unsupported pending job kind"
            );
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
            if !matches!(kind, Credential | OptionalCredential) || row[field].is_null() {
                continue;
            }
            let guild = row["guild_id"]
                .as_str()
                .context("invalid credential scope")?;
            let record_key = if self.target == "webhook_registry" {
                "webhook_id"
            } else {
                "user_id"
            };
            let id = row[record_key]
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
    let optional = matches!(kind, OptionalCredential | OptionalTimestamp);
    let Some(value) = value else {
        ensure!(optional, "required field is missing");
        return Ok(Value::Null);
    };
    ensure!(!value.contains('\0'), "NUL byte is unsupported");
    match kind {
        Snowflake => {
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
        Integer => {
            let number: i32 = value.parse()?;
            ensure!(number >= 0, "negative counter");
            Ok(Value::from(number))
        }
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
        Credential | OptionalCredential => {
            ensure!(
                !value.is_empty() && !value.starts_with("enc:"),
                "unsupported source credential"
            );
            Ok(Value::String(value))
        }
        Text => Ok(Value::String(value)),
        Reminder => {
            let payload: Value = serde_json::from_str(&value)?;
            let object = payload.as_object().context("invalid reminder payload")?;
            let message = object
                .get("message")
                .and_then(Value::as_str)
                .context("invalid reminder message")?;
            ensure!(
                object.len() == 1 && !message.is_empty() && !message.contains('\0'),
                "invalid reminder payload"
            );
            Ok(payload)
        }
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
        assert!(normalize_source(Some("-1".into()), Bigint).is_err());
        assert!(normalize_source(Some("2147483648".into()), Integer).is_err());
        assert!(normalize_source(Some("{broken".into()), Reminder).is_err());
        assert!(
            normalize_source(Some("{\"message\":\"a\",\"extra\":1}".into()), Reminder).is_err()
        );
        assert_eq!(
            normalize_source(Some("0000-00-00 00:00:00".into()), OptionalTimestamp).unwrap(),
            Value::Null
        );
        assert!(normalize_source(Some("0000-00-00 00:00:00".into()), Timestamp).is_err());
    }
}
