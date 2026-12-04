use anyhow::{Context, Result, ensure};
use rustybot_credential_crypto::CredentialCrypto;
use serde_json::{Map, Value};
use sha2::{Digest as _, Sha256};
use sqlx::{Row, mysql::MySqlRow};

mod active;
mod archive;
mod cms;
mod global;
mod knowledge;
mod logging;
mod member_links;
mod network;
mod poe2;
mod reference;
mod schedules;

pub(crate) type Record = Map<String, Value>;

#[derive(Clone, Copy)]
enum Kind {
    Snowflake,
    OptionalSnowflake,
    Text,
    OptionalText,
    Boolean,
    Bigint,
    OptionalBigint,
    Integer,
    OptionalInteger,
    SignedInt,
    OptionalSignedInt,
    SignedBigint,
    Float,
    OptionalFloat,
    NativeFloat,
    OptionalNativeFloat,
    OptionalDecimal,
    TinyUnsigned,
    Date,
    Time,
    Timestamp,
    OptionalTimestamp,
    JsonObject,
    OptionalJson,
    SnowflakeArray,
    Credential,
    Unsigned,
    OptionalUnsigned,
    PobShare,
    PobSummary,
    TextArray,
    Digest,
    ArchiveBody,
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

pub(crate) fn mappings() -> impl Iterator<Item = Dataset> {
    DATASETS
        .iter()
        .chain(active::DATASETS)
        .chain(global::DATASETS)
        .chain(poe2::DATASETS)
        .chain([&schedules::DATASET])
        .chain(network::DATASETS)
        .chain(logging::DATASETS)
        .chain(reference::DATASETS)
        .chain(archive::DATASETS)
        .chain(cms::DATASETS)
        .chain(knowledge::DATASETS)
        .chain([&member_links::DATASET])
        .copied()
}

// These tables contribute values to the aggregate progression destination.
pub(crate) const PROGRESSION_INPUTS: &[&str] = &["economy_wallets", "reputation"];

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
        query: "WITH progression_keys AS (
                    SELECT guild_id, user_id FROM member_xp
                    UNION SELECT guild_id, user_id FROM economy_wallets
                    UNION SELECT guild_id, user_id FROM reputation
                )
                SELECT CAST(k.guild_id AS CHAR) AS guild_id, CAST(k.user_id AS CHAR) AS user_id,
                       CAST(CAST(COALESCE(x.text_xp, 0) AS DECIMAL(20,0)) + COALESCE(x.voice_xp, 0) AS CHAR) AS xp,
                       CAST(COALESCE(x.level, 0) AS CHAR) AS level,
                       CAST(COALESCE(x.message_count, 0) AS CHAR) AS messages,
                       CAST(COALESCE(w.balance, 0) AS CHAR) AS coins,
                       CAST(COALESCE(r.points, 0) AS CHAR) AS reputation,
                       CAST(x.last_xp_at AS CHAR) AS last_xp_at,
                       CAST(w.last_daily_at AS CHAR) AS last_daily_at,
                       CAST(r.updated_at AS CHAR) AS noctis_reputation_updated_at,
                       CAST(GREATEST(
                           COALESCE(x.updated_at, w.updated_at, r.updated_at),
                           COALESCE(w.updated_at, x.updated_at, r.updated_at),
                           COALESCE(r.updated_at, x.updated_at, w.updated_at)
                       ) AS CHAR) AS updated_at
                FROM progression_keys k LEFT JOIN member_xp x USING (guild_id, user_id)
                LEFT JOIN economy_wallets w ON w.guild_id = k.guild_id AND w.user_id = k.user_id
                LEFT JOIN reputation r ON r.guild_id = k.guild_id AND r.user_id = k.user_id
                ORDER BY k.guild_id, k.user_id LIMIT ? OFFSET ?",
        keys: &["guild_id", "user_id"],
        fields: &[
            ("guild_id", Snowflake),
            ("user_id", Snowflake),
            ("xp", Bigint),
            ("level", Integer),
            ("messages", Bigint),
            ("coins", Bigint),
            ("reputation", Bigint),
            ("last_xp_at", OptionalTimestamp),
            ("last_daily_at", OptionalTimestamp),
            ("noctis_reputation_updated_at", OptionalTimestamp),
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
    Dataset {
        source: "audit_log_cursor",
        target: "audit_log_cursor",
        query: "SELECT CAST(guild_id AS CHAR) AS guild_id,
                       CAST(last_entry_id AS CHAR) AS entry_id, CAST(updated_at AS CHAR) AS updated_at
                FROM audit_log_cursor ORDER BY guild_id LIMIT ? OFFSET ?",
        keys: &["guild_id"],
        fields: &[("guild_id", Snowflake), ("entry_id", Snowflake), ("updated_at", Timestamp)],
    },
    Dataset {
        source: "level_rewards",
        target: "level_rewards",
        query: "SELECT CAST(guild_id AS CHAR) AS guild_id, CAST(level AS CHAR) AS level,
                       CAST(role_id AS CHAR) AS role_id, CAST(remove_previous AS CHAR) AS remove_previous
                FROM level_rewards ORDER BY guild_id, level, role_id LIMIT ? OFFSET ?",
        keys: &["guild_id", "level", "role_id"],
        fields: &[
            ("guild_id", Snowflake),
            ("level", Integer),
            ("role_id", Snowflake),
            ("remove_previous", Boolean),
        ],
    },
    Dataset {
        source: "voice_affinity",
        target: "voice_affinity",
        query: "SELECT CAST(guild_id AS CHAR) AS guild_id,
                       LEAST(CAST(user_a AS CHAR CHARACTER SET ascii) COLLATE ascii_bin,
                             CAST(user_b AS CHAR CHARACTER SET ascii) COLLATE ascii_bin) AS first_user_id,
                       GREATEST(CAST(user_a AS CHAR CHARACTER SET ascii) COLLATE ascii_bin,
                                CAST(user_b AS CHAR CHARACTER SET ascii) COLLATE ascii_bin) AS second_user_id,
                       CAST(seconds AS CHAR) AS shared_seconds,
                       CAST(last_together_at AS CHAR) AS updated_at
                FROM voice_affinity ORDER BY guild_id, first_user_id, second_user_id, user_a
                LIMIT ? OFFSET ?",
        keys: &["guild_id", "first_user_id", "second_user_id"],
        fields: &[
            ("guild_id", Snowflake),
            ("first_user_id", Snowflake),
            ("second_user_id", Snowflake),
            ("shared_seconds", Bigint),
            ("updated_at", OptionalTimestamp),
        ],
    },
    Dataset {
        source: "welcome_recruitment_messages",
        target: "welcome_recruitment_messages",
        query: "SELECT CAST(guild_id AS CHAR) AS guild_id, CAST(channel_id AS CHAR) AS channel_id,
                       CAST(message_id AS CHAR) AS message_id, CAST(user_id AS CHAR) AS user_id,
                       CAST(created_at AS CHAR) AS created_at, CAST(created_at AS CHAR) AS updated_at
                FROM welcome_recruitment_messages ORDER BY guild_id, message_id, channel_id, user_id
                LIMIT ? OFFSET ?",
        keys: &["guild_id", "message_id"],
        fields: &[
            ("guild_id", Snowflake),
            ("channel_id", Snowflake),
            ("message_id", Snowflake),
            ("user_id", Snowflake),
            ("created_at", Timestamp),
            ("updated_at", Timestamp),
        ],
    },
    Dataset {
        source: "daily_blessing_config",
        target: "daily_blessing_config",
        query: "SELECT CAST(guild_id AS CHAR) AS guild_id,
                       CAST(NULLIF(channel_id, 0) AS CHAR) AS channel_id,
                       CASE WHEN post_hour < 24 AND post_minute < 60
                            THEN CONCAT(LPAD(post_hour, 2, '0'), ':', LPAD(post_minute, 2, '0'), ':00')
                       END AS local_time,
                       'Europe/Warsaw' AS timezone, CAST(enabled AS CHAR) AS enabled,
                       CASE WHEN last_post_on IS NULL THEN JSON_OBJECT()
                            ELSE JSON_OBJECT('last_post_on', CAST(last_post_on AS CHAR))
                       END AS settings,
                       CAST(updated_at AS CHAR) AS updated_at
                FROM daily_blessing_config ORDER BY guild_id LIMIT ? OFFSET ?",
        keys: &["guild_id"],
        fields: &[
            ("guild_id", Snowflake),
            ("channel_id", OptionalSnowflake),
            ("local_time", Time),
            ("timezone", Text),
            ("enabled", Boolean),
            ("settings", JsonObject),
            ("updated_at", Timestamp),
        ],
    },
    Dataset {
        source: "arpg_games",
        target: "arpg_games",
        query: "SELECT slug AS game_key, name, CAST(id AS CHAR) AS legacy_id,
                       CAST(steam_app_id AS CHAR) AS steam_app_id,
                       CASE WHEN JSON_VALID(categories_json) AND JSON_VALID(tags_json) THEN
                           JSON_OBJECT('short_name', short_name, 'season_keyword', season_keyword,
                                       'description', description,
                                       'categories', JSON_EXTRACT(categories_json, '$'),
                                       'tags', JSON_EXTRACT(tags_json, '$'),
                                       'official_url', official_url, 'logo_url', logo_url,
                                       'banner_url', banner_url, 'accent_color', accent_color,
                                       'steam_player_count', steam_player_count,
                                       'steam_players_updated_at', steam_players_updated_at,
                                       'is_official', is_official, 'is_dormant', is_dormant,
                                       'is_coming_soon', is_coming_soon, 'featured', featured,
                                       'sort_order', sort_order)
                       END AS settings,
                       CAST(created_at AS CHAR) AS created_at, CAST(updated_at AS CHAR) AS updated_at
                FROM arpg_games ORDER BY slug LIMIT ? OFFSET ?",
        keys: &["game_key"],
        fields: &[
            ("game_key", Text),
            ("name", Text),
            ("legacy_id", Bigint),
            ("steam_app_id", OptionalBigint),
            ("settings", JsonObject),
            ("created_at", Timestamp),
            ("updated_at", Timestamp),
        ],
    },
    Dataset {
        source: "arpg_seasons",
        target: "arpg_seasons",
        query: "SELECT CAST(s.id AS CHAR) AS legacy_id, g.slug AS game_key, s.name,
                       CAST(s.starts_at AS CHAR) AS starts_at, CAST(s.ends_at AS CHAR) AS ends_at,
                       JSON_OBJECT('description', s.description, 'start_confirmed', s.start_confirmed,
                                   'end_confirmed', s.end_confirmed, 'time_unknown', s.time_unknown,
                                   'start_override_text', s.start_override_text,
                                   'end_override_text', s.end_override_text,
                                   'additional_text', s.additional_text, 'source_url', s.source_url,
                                   'source_kind', s.source_kind, 'source_name', s.source_name,
                                   'source_checked_at', s.source_checked_at,
                                   'patch_notes_url', s.patch_notes_url, 'is_side_event', s.is_side_event
                       ) AS details, CAST(s.created_at AS CHAR) AS created_at,
                       CAST(s.updated_at AS CHAR) AS updated_at
                FROM arpg_seasons s LEFT JOIN arpg_games g ON g.id = s.game_id
                ORDER BY s.id LIMIT ? OFFSET ?",
        keys: &["legacy_id"],
        fields: &[
            ("legacy_id", Bigint),
            ("game_key", Text),
            ("name", Text),
            ("starts_at", OptionalTimestamp),
            ("ends_at", OptionalTimestamp),
            ("details", JsonObject),
            ("created_at", Timestamp),
            ("updated_at", Timestamp),
        ],
    },
    Dataset {
        source: "arpg_steam_player_samples",
        target: "arpg_steam_player_samples",
        query: "SELECT g.slug AS game_key, CAST(s.sampled_at AS CHAR) AS sampled_at,
                       CAST(s.player_count AS CHAR) AS player_count, CAST(s.created_at AS CHAR) AS created_at
                FROM arpg_steam_player_samples s LEFT JOIN arpg_games g ON g.id = s.game_id
                ORDER BY s.game_id, s.sampled_at LIMIT ? OFFSET ?",
        keys: &["game_key", "sampled_at"],
        fields: &[
            ("game_key", Text),
            ("sampled_at", Timestamp),
            ("player_count", Bigint),
            ("created_at", Timestamp),
        ],
    },
];

pub(crate) struct DeferredSource {
    pub table: &'static str,
    pub count: &'static str,
    pub reason: &'static str,
}

pub(crate) const DEFERRED_SOURCES: &[DeferredSource] = &[
    DeferredSource {
        table: "archived_messages",
        count: archive::COUNT_ARCHIVE_RESIDUAL,
        reason: "guild archive row lacks a valid guild, channel, message or author ID",
    },
    DeferredSource {
        table: "archived_attachments",
        count: archive::COUNT_ATTACHMENTS_RESIDUAL,
        reason: "retained attachment lacks a matching guild, channel, message, author or storage flag",
    },
    DeferredSource {
        table: "message_cache",
        count: archive::COUNT_CACHE_RESIDUAL,
        reason: "cached message preview lacks verified guild or author attribution",
    },
    DeferredSource {
        table: "scheduled_tasks",
        count: schedules::COUNT_UNSUPPORTED,
        reason: "pending jobs need a runtime handoff or trusted subject attribution",
    },
    DeferredSource {
        table: "pob_poe_oauth_tokens",
        count: "SELECT COUNT(*) FROM pob_poe_oauth_tokens",
        reason: "global encrypted credentials need an approved destination scope",
    },
    DeferredSource {
        table: "tickets",
        count: "SELECT COUNT(*) FROM tickets WHERE transcript_path IS NOT NULL AND CHAR_LENGTH(transcript_path) > 0",
        reason: "transcript references need a safe file importer and ticket mapping",
    },
];

impl Dataset {
    pub fn decode_source(self, row: &MySqlRow) -> Result<Record> {
        if self.target == schedules::DATASET.target {
            return schedules::decode_source(row);
        }
        if self.target == "arpg_steam_discord_monitors" {
            let diagnostic: String = row
                .try_get("unattributed_error")
                .map_err(|_| bad_field("last_error"))?;
            ensure!(
                diagnostic == "0",
                "Steam monitor diagnostic needs subject attribution"
            );
        }
        let mut record = Record::new();
        for &(name, kind) in self.fields {
            if matches!(kind, NativeFloat | OptionalNativeFloat) {
                let value = row
                    .try_get::<Option<f64>, _>(name)
                    .map_err(|_| bad_field(name))?;
                let value = match value {
                    Some(number) => Value::Number(
                        serde_json::Number::from_f64(number).with_context(|| bad_field(name))?,
                    ),
                    None if matches!(kind, OptionalNativeFloat) => Value::Null,
                    None => return Err(bad_field(name)),
                };
                record.insert(name.to_owned(), value);
                continue;
            }
            let value = match kind {
                Credential | PobShare | ArchiveBody => row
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
        if self.target == "noctis_network_item_history" {
            let source: String = row
                .try_get("hash_source_type")
                .map_err(|_| bad_field("item_key"))?;
            let external = record["external_id"]
                .as_str()
                .context("invalid news identity")?;
            let url = record["url"].as_str().context("invalid news identity")?;
            // Match the source and M-05 identity: provider, LF, and external ID or URL.
            let identity = if external.is_empty() { url } else { external };
            let mut hash = Sha256::new();
            hash.update(source.as_bytes());
            hash.update(b"\n");
            hash.update(identity.as_bytes());
            let key = hash.finalize();
            let expected = format!("\\x{}", sha_hex(&key));
            ensure!(
                record["item_key"] == expected,
                "legacy monitor item hash does not match"
            );
        }
        if self.target == "voice_affinity" {
            ensure!(
                record["first_user_id"] != record["second_user_id"],
                "self-affinity pair"
            );
        }
        if self.target == "temp_voice_creators" {
            ensure!(
                record["ownerless"].as_bool() == Some(false),
                "ownerless creator needs a runtime mapping"
            );
        }
        if self.target == "temp_voice_channels" {
            ensure!(
                record["waiting_room"].as_bool() == Some(false),
                "waiting room needs a runtime mapping"
            );
        }
        logging::project(self.source, &mut record)?;
        reference::validate(self.target, row, &record)?;
        knowledge::validate(self.target, row, &record)?;
        if self.source == member_links::DATASET.source {
            member_links::project(row, &mut record)?;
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
        if self.source == member_links::DATASET.source {
            // Preserve any existing owner slot. The subsequent comparison
            // rejects a differing row. The second, guild-scoped subject key
            // rejects a profile already claimed by another user.
            return format!(
                "INSERT INTO public.{table} (id, {columns})
                 SELECT gen_random_uuid(), {columns} FROM jsonb_populate_recordset(NULL::public.{table}, $1)
                 ON CONFLICT ({keys}) DO NOTHING"
            );
        }
        let mut updates = self
            .fields
            .iter()
            .filter(|(name, _)| !self.keys.contains(name))
            .map(|(name, _)| format!("{name} = EXCLUDED.{name}"))
            .collect::<Vec<_>>()
            .join(", ");
        if table == "archived_attachments" {
            for field in [
                "actual_byte_size",
                "media_sha256",
                "manifest_sha256",
                "media_bytes",
            ] {
                updates.push_str(&format!(
                    ", {field} = CASE WHEN EXCLUDED.source_stored THEN archived_attachments.{field} END"
                ));
            }
        }
        // Wiki replay must never replace a live draft, publication, revision or grant.
        // The normal read-back and checksum check rejects a differing conflict.
        let conflict = if updates.is_empty() || knowledge::initial_replay_only(table) {
            "DO NOTHING".to_owned()
        } else {
            format!("DO UPDATE SET {updates}")
        };
        format!(
            "INSERT INTO public.{table} ({columns})
             SELECT {columns} FROM jsonb_populate_recordset(NULL::public.{table}, $1)
             ON CONFLICT ({keys}) {conflict}"
        )
    }

    pub fn select_sql(self) -> String {
        let table = self.target;
        let projection = self
            .fields
            .iter()
            .map(|(name, kind)| {
                if matches!(kind, OptionalDecimal) {
                    format!("t.{name}::TEXT AS {name}")
                } else {
                    format!("t.{name}")
                }
            })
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

    pub fn count_sql(self) -> String {
        let table = self.target;
        if self.source == member_links::DATASET.source {
            // Independently created profiles are outside this source snapshot.
            return format!(
                "SELECT count(*) FROM public.{table}
                 WHERE provider IN ('poe_account', 'poe_ninja')
                   AND attributes @> '{{\"noctis_member_link\": true}}'::jsonb"
            );
        }
        format!("SELECT count(*) FROM public.{table}")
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
            if matches!(
                kind,
                Float | OptionalFloat | NativeFloat | OptionalNativeFloat
            ) && !row[field].is_null()
            {
                let number = row[field].as_f64().with_context(|| bad_field(field))?;
                row.insert(field.to_owned(), Value::from(number));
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
            if !matches!(kind, Credential | PobShare | ArchiveBody) || row[field].is_null() {
                continue;
            }
            let value = row[field].as_str().context("invalid credential field")?;
            let transformed = if matches!(kind, PobShare) {
                let owner = row["user_id"].as_str().context("invalid PoB owner")?;
                let id = row["legacy_id"]
                    .as_u64()
                    .context("invalid PoB build identifier")?;
                transform(
                    "global-pob-account",
                    self.target,
                    &format!("{owner}:{id}"),
                    field,
                    value,
                )?
            } else if matches!(kind, ArchiveBody) {
                let owner = row["author_user_id"]
                    .as_str()
                    .context("invalid archive owner")?;
                let id = row["message_id"]
                    .as_str()
                    .context("invalid archive message")?;
                transform(
                    "global-archive-author",
                    self.target,
                    &format!("{owner}:{id}"),
                    field,
                    value,
                )?
            } else {
                let guild = row["guild_id"]
                    .as_str()
                    .context("invalid credential scope")?;
                let id = row["webhook_id"]
                    .as_str()
                    .context("invalid credential owner")?;
                transform(guild, self.target, id, field, value)?
            };
            row.insert(field.to_owned(), Value::String(transformed));
        }
        Ok(row)
    }
}

fn sha_hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut hex = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(hex, "{byte:02x}").expect("write hexadecimal into a string");
    }
    hex
}

fn bad_field(field: &str) -> anyhow::Error {
    anyhow::anyhow!("invalid field {field}")
}

fn normalize_source(value: Option<String>, kind: Kind) -> Result<Value> {
    let optional = matches!(
        kind,
        OptionalText
            | OptionalSnowflake
            | OptionalInteger
            | OptionalBigint
            | OptionalUnsigned
            | OptionalSignedInt
            | OptionalTimestamp
            | OptionalFloat
            | OptionalDecimal
            | OptionalJson
    );
    let Some(value) = value else {
        ensure!(optional, "required field is missing");
        return Ok(Value::Null);
    };
    ensure!(!value.contains('\0'), "NUL byte is unsupported");
    match kind {
        Snowflake | OptionalSnowflake => {
            ensure!(
                value
                    .parse::<u64>()
                    .is_ok_and(|id| id > 0 && id.to_string() == value),
                "invalid snowflake"
            );
            Ok(Value::String(value))
        }
        Boolean => Ok(Value::Bool(value.parse::<i8>()? != 0)),
        Bigint | OptionalBigint => {
            let number: i64 = value.parse()?;
            ensure!(number >= 0, "negative counter");
            Ok(Value::from(number))
        }
        Unsigned | OptionalUnsigned => Ok(Value::from(value.parse::<u64>()?)),
        SignedBigint => Ok(Value::from(value.parse::<i64>()?)),
        SignedInt | OptionalSignedInt => Ok(Value::from(value.parse::<i32>()?)),
        Float | OptionalFloat => {
            let number = serde_json::Number::from_f64(value.parse()?).context("nonfinite float")?;
            Ok(Value::Number(number))
        }
        OptionalDecimal => {
            let (whole, fraction) = value.split_once('.').context("missing decimal scale")?;
            ensure!(
                whole.bytes().all(|byte| byte.is_ascii_digit())
                    && (1..=12).contains(&whole.len())
                    && fraction.len() == 2
                    && fraction.bytes().all(|byte| byte.is_ascii_digit()),
                "invalid nonnegative decimal average"
            );
            Ok(Value::String(value))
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
        Time => Ok(Value::String(
            value.parse::<jiff::civil::Time>()?.to_string(),
        )),
        Timestamp | OptionalTimestamp => {
            if optional && value.starts_with("0000-00-00") {
                return Ok(Value::Null);
            }
            let utc = format!("{}Z", value.replacen(' ', "T", 1));
            Ok(Value::String(utc.parse::<jiff::Timestamp>()?.to_string()))
        }
        PobShare => {
            ensure!(
                value.len() == 32
                    && value
                        .bytes()
                        .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')),
                "invalid PoB share identifier"
            );
            Ok(Value::String(value))
        }
        PobSummary => {
            if !value.is_empty() {
                let summary: Value = serde_json::from_str(&value)?;
                ensure!(summary.is_object(), "invalid PoB summary");
            }
            Ok(Value::String(value))
        }
        Credential => {
            ensure!(
                !value.is_empty() && !value.starts_with("enc:"),
                "unsupported source credential"
            );
            Ok(Value::String(value))
        }
        JsonObject => {
            let json: Value = serde_json::from_str(&value)?;
            ensure!(json.is_object(), "invalid JSON object");
            Ok(json)
        }
        OptionalJson => Ok(serde_json::from_str(&value)?),
        SnowflakeArray => {
            let values = serde_json::from_str::<Vec<String>>(&value)?;
            values
                .into_iter()
                .map(|id| normalize_source(Some(id), Snowflake))
                .collect()
        }
        TextArray => {
            let words: Vec<String> = serde_json::from_str(&value)?;
            ensure!(
                words.iter().all(|word| !word.contains('\0')),
                "invalid text array"
            );
            Ok(Value::from(words))
        }
        Digest => {
            ensure!(
                value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()),
                "invalid digest"
            );
            Ok(Value::String(format!("\\x{}", value.to_ascii_lowercase())))
        }
        Text | OptionalText | ArchiveBody => Ok(Value::String(value)),
        NativeFloat | OptionalNativeFloat => {
            anyhow::bail!("native doubles must use the wire value")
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
