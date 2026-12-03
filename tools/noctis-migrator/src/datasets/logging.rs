use anyhow::{Context, Result, ensure};
use serde_json::Value;

use super::{Dataset, Kind::*, Record};

pub(super) const DATASETS: &[Dataset] = &[
    Dataset {
        source: "logging_channel_state",
        target: "logging_channel_state",
        query: "SELECT CAST(guild_id AS CHAR) AS guild_id, CAST(channel_id AS CHAR) AS channel_id, payload AS state,
                       CAST(updated_at AS CHAR) AS updated_at
                FROM logging_channel_state ORDER BY guild_id, channel_id LIMIT ? OFFSET ?",
        keys: &["guild_id", "channel_id"],
        fields: &[("guild_id", Snowflake), ("channel_id", Snowflake), ("state", JsonObject), ("updated_at", Timestamp)],
    },
    Dataset {
        source: "logging_guild_state",
        target: "logging_guild_state",
        query: "SELECT CAST(guild_id AS CHAR) AS guild_id, payload AS state,
                       CAST(updated_at AS CHAR) AS updated_at
                FROM logging_guild_state ORDER BY guild_id LIMIT ? OFFSET ?",
        keys: &["guild_id"],
        fields: &[("guild_id", Snowflake), ("state", JsonObject), ("updated_at", Timestamp)],
    },
    Dataset {
        source: "logging_member_state",
        target: "logging_member_state",
        query: "SELECT CAST(guild_id AS CHAR) AS guild_id, CAST(user_id AS CHAR) AS user_id, payload AS state,
                       CAST(updated_at AS CHAR) AS updated_at
                FROM logging_member_state ORDER BY guild_id, user_id LIMIT ? OFFSET ?",
        keys: &["guild_id", "user_id"],
        fields: &[("guild_id", Snowflake), ("user_id", Snowflake), ("state", JsonObject), ("updated_at", Timestamp)],
    },
    Dataset {
        source: "logging_role_state",
        target: "logging_role_state",
        query: "SELECT CAST(guild_id AS CHAR) AS guild_id, CAST(role_id AS CHAR) AS role_id, payload AS state,
                       CAST(updated_at AS CHAR) AS updated_at
                FROM logging_role_state ORDER BY guild_id, role_id LIMIT ? OFFSET ?",
        keys: &["guild_id", "role_id"],
        fields: &[("guild_id", Snowflake), ("role_id", Snowflake), ("state", JsonObject), ("updated_at", Timestamp)],
    },
];

enum Field {
    Text,
    Identifier,
    Bool,
    Int,
    Bits,
    Roles,
}

pub(super) fn project(table: &str, record: &mut Record) -> Result<()> {
    use Field::*;

    let fields: &[(&str, Field)] = match table {
        "logging_channel_state" => &[
            ("name", Text),
            ("parent_id", Identifier),
            ("nsfw", Bool),
            ("position", Int),
        ],
        "logging_guild_state" => &[
            ("name", Text),
            ("owner_id", Identifier),
            ("verification_level", Int),
        ],
        "logging_member_state" => &[("nick", Text), ("roles", Roles)],
        "logging_role_state" => &[
            ("name", Text),
            ("position", Int),
            ("permissions", Bits),
            ("mentionable", Bool),
        ],
        _ => return Ok(()),
    };
    let input = record["state"]
        .as_object()
        .context("invalid logging snapshot")?;
    let mut projected = Record::new();
    for (name, field) in fields {
        let Some(value) = input.get(*name) else {
            continue;
        };
        if value.is_null() {
            if matches!(field, Text | Identifier) {
                projected.insert((*name).to_owned(), Value::Null);
            }
            continue;
        }
        let value = match field {
            Text => Value::String(
                value
                    .as_str()
                    .context("invalid logging text field")?
                    .to_owned(),
            ),
            Identifier => Value::String(unsigned(value, false)?),
            Bits => Value::String(unsigned(value, true)?),
            Bool => Value::Bool(value.as_bool().context("invalid logging boolean")?),
            Int => Value::from(value.as_i64().context("invalid logging integer")?),
            Roles => {
                let mut ids = value
                    .as_array()
                    .context("invalid logging role set")?
                    .iter()
                    .map(|value| unsigned(value, false))
                    .collect::<Result<Vec<_>>>()?;
                ids.sort_unstable();
                ids.dedup();
                Value::from(ids)
            }
        };
        projected.insert((*name).to_owned(), value);
    }
    record.insert("state".to_owned(), Value::Object(projected));
    Ok(())
}

fn unsigned(value: &Value, allow_zero: bool) -> Result<String> {
    let n = if let Some(text) = value.as_str() {
        let n: u64 = text.parse().context("invalid logging identifier or bits")?;
        ensure!(
            n.to_string() == text,
            "noncanonical logging identifier or bits"
        );
        n
    } else {
        value
            .as_u64()
            .context("invalid logging identifier or bits")?
    };
    ensure!(allow_zero || n != 0, "zero logging identifier");
    Ok(n.to_string())
}
