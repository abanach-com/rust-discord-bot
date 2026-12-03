use anyhow::{Context, Result, ensure};
use serde_json::Value;
use sqlx::{Row, mysql::MySqlRow};

use super::{Dataset, Kind::*, Record, bad_field, normalize_source};

macro_rules! known_kinds {
    () => {
        "('daily_blessing', 'data_retention', 'member_xp_snapshot', 'poe2_builds_sync',
          'poe2_economy_sync', 'poe2_meta_sync', 'poe2_stats_sync', 'tempvoice_cleanup',
          'voice_affinity_tick', 'voice_xp_tick')"
    };
}

pub(super) const COUNT_UNSUPPORTED: &str = concat!(
    "SELECT COUNT(*) FROM scheduled_tasks WHERE completed_at IS NULL AND failed_at IS NULL
      AND BINARY task_type NOT IN ",
    known_kinds!()
);

const RETENTION_FIELDS: &[&str] = &[
    "interval_seconds",
    "batch_size",
    "gateway_events_days",
    "message_cache_days",
    "modmail_days",
    "automod_events_days",
    "voice_state_days",
    "error_history_days",
    "archived_messages_days",
    "voice_affinity_days",
    "archived_attachments_days",
    "scheduled_tasks_days",
];
const TEMPVOICE_FIELDS: &[&str] = &["guild_id", "interval_seconds", "age_seconds", "batch_size"];

pub(super) const DATASET: Dataset = Dataset {
    source: "scheduled_tasks",
    target: "noctis_recurring_schedules",
    query: concat!(
        "SELECT CAST(id AS CHAR) AS legacy_id, task_type AS job_kind, payload,
                CAST(run_at AS CHAR) AS initial_run_at,
                CAST(attempt_count AS CHAR) AS attempt_count, CAST(max_attempts AS CHAR) AS max_attempts,
                CAST(claimed_at IS NOT NULL OR locked_by IS NOT NULL OR last_error IS NOT NULL AS CHAR) AS unsettled
         FROM scheduled_tasks WHERE completed_at IS NULL AND failed_at IS NULL AND BINARY task_type IN ",
        known_kinds!(),
        " ORDER BY id LIMIT ? OFFSET ?"
    ),
    keys: &["legacy_id"],
    fields: &[
        ("legacy_id", Unsigned),
        ("job_kind", Text),
        ("initial_run_at", Timestamp),
        ("attempt_count", Bigint),
        ("max_attempts", Bigint),
        ("guild_id", OptionalSnowflake),
        ("interval_seconds", OptionalSignedInt),
        ("age_seconds", OptionalSignedInt),
        ("batch_size", OptionalSignedInt),
        ("gateway_events_days", OptionalSignedInt),
        ("message_cache_days", OptionalSignedInt),
        ("modmail_days", OptionalSignedInt),
        ("automod_events_days", OptionalSignedInt),
        ("voice_state_days", OptionalSignedInt),
        ("error_history_days", OptionalSignedInt),
        ("archived_messages_days", OptionalSignedInt),
        ("voice_affinity_days", OptionalSignedInt),
        ("archived_attachments_days", OptionalSignedInt),
        ("scheduled_tasks_days", OptionalSignedInt),
    ],
};

pub(super) fn decode_source(row: &MySqlRow) -> Result<Record> {
    let get = |field: &'static str| {
        row.try_get::<String, _>(field)
            .map_err(|_| bad_field(field))
    };
    ensure!(
        get("unsettled")? == "0",
        "pending schedule has an unresolved claim or failure"
    );
    let payload: Value =
        serde_json::from_str(&get("payload")?).map_err(|_| bad_field("payload"))?;
    let payload = payload.as_object().context("invalid schedule parameters")?;
    let job_kind = get("job_kind")?;
    let allowed = match job_kind.as_str() {
        "data_retention" => RETENTION_FIELDS,
        "tempvoice_cleanup" => TEMPVOICE_FIELDS,
        _ => &[],
    };
    ensure!(
        payload
            .keys()
            .all(|field| allowed.contains(&field.as_str())),
        "unrecognized schedule parameter"
    );

    let mut record = Record::new();
    for &(field, kind) in DATASET.fields {
        let value = match field {
            "legacy_id" | "job_kind" | "initial_run_at" | "attempt_count" | "max_attempts" => {
                Some(get(field)?)
            }
            "guild_id" => match payload.get(field) {
                None | Some(Value::Null) => None,
                Some(Value::String(value)) if value == "0" => None,
                Some(Value::Number(value)) if value.as_u64() == Some(0) => None,
                Some(Value::String(value)) => Some(value.clone()),
                Some(Value::Number(value)) if value.is_u64() => Some(value.to_string()),
                _ => return Err(bad_field(field)),
            },
            _ => match payload.get(field) {
                None => None,
                Some(Value::Number(value)) if value.is_i64() => Some(value.to_string()),
                _ => return Err(bad_field(field)),
            },
        };
        record.insert(
            field.to_owned(),
            normalize_source(value, kind).map_err(|_| bad_field(field))?,
        );
    }
    ensure!(
        record["attempt_count"].as_i64() < record["max_attempts"].as_i64(),
        "pending schedule has exhausted its retries"
    );
    Ok(record)
}
