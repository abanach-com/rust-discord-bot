use super::{Dataset, Kind::*};

macro_rules! media_candidates {
    () => {
        "WITH policy AS (
            SELECT MAX(CAST(JSON_VALUE(payload, '$.archived_messages_days') AS SIGNED)) AS msg_days,
                   MAX(CAST(JSON_VALUE(payload, '$.archived_attachments_days') AS SIGNED)) AS file_days
            FROM scheduled_tasks WHERE task_type = 'data_retention' AND completed_at IS NULL AND failed_at IS NULL
         ), candidates AS (
            SELECT a.*, m.author_id AS parent_author,
                CASE WHEN p.file_days > 0 THEN TIMESTAMPADD(DAY, p.file_days, a.created_at) END AS file_expiry,
                CASE WHEN p.msg_days > 0 THEN TIMESTAMPADD(DAY, p.msg_days, m.created_at) END AS parent_expiry
            FROM archived_attachments a CROSS JOIN policy p
            LEFT JOIN archived_messages m ON m.guild_id = a.guild_id AND m.channel_id = a.channel_id
                AND m.message_id = a.message_id AND m.author_id = a.author_id
         ), retained AS (
            SELECT *, COALESCE(LEAST(file_expiry, parent_expiry), file_expiry, parent_expiry) AS expires_at
            FROM candidates WHERE (file_expiry IS NULL OR file_expiry > @noctis_replay_as_of)
                AND (parent_expiry IS NULL OR parent_expiry > @noctis_replay_as_of)
         ) "
    };
}

macro_rules! media_scope {
    () => {
        "guild_id IS NOT NULL AND guild_id > 0 AND channel_id > 0 AND message_id > 0
         AND attachment_id > 0 AND author_id > 0 AND parent_author IS NOT NULL AND stored IN (0, 1)
         AND is_image IN (0, 1)"
    };
}

macro_rules! preview_scope {
    () => {
        "a.guild_id IS NOT NULL AND a.author_id IS NOT NULL AND a.author_id > 0"
    };
}

// Keep the residual predicates complementary to the projections.
pub(super) const COUNT_ARCHIVE_RESIDUAL: &str =
    "SELECT COUNT(*) FROM archived_messages WHERE guild_id IS NOT NULL
       AND (guild_id = 0 OR channel_id = 0 OR message_id = 0 OR author_id = 0)";
pub(super) const COUNT_ATTACHMENTS_RESIDUAL: &str = concat!(
    media_candidates!(),
    "SELECT COUNT(*) FROM retained WHERE NOT (",
    media_scope!(),
    ")"
);
pub(super) const COUNT_CACHE_RESIDUAL: &str = concat!(
    "SELECT COUNT(*) FROM message_cache a WHERE NOT (",
    preview_scope!(),
    ")"
);

macro_rules! archive_policy {
    ($field:literal, $table:literal, $scope:expr) => {
        concat!(
            "WITH policy AS (
                 SELECT COALESCE(MAX(CAST(JSON_VALUE(payload, '$.", $field, "') AS SIGNED)), 0) AS days
                 FROM scheduled_tasks WHERE task_type = 'data_retention' AND completed_at IS NULL AND failed_at IS NULL
             ), candidates AS (
                 SELECT a.*, CASE WHEN p.days > 0 THEN TIMESTAMPADD(DAY, p.days, a.created_at) END AS expires_at
                 FROM ", $table, " a CROSS JOIN policy p WHERE ", $scope, "
             ) "
        )
    };
}

pub(super) const DATASETS: &[Dataset] = &[
    Dataset {
        source: "archived_messages",
        target: "archived_messages",
        query: concat!(
            archive_policy!(
                "archived_messages_days",
                "archived_messages",
                "a.guild_id > 0 AND a.channel_id > 0 AND a.message_id > 0 AND a.author_id > 0"
            ),
            "SELECT CAST(a.guild_id AS CHAR) AS guild_id, CAST(a.message_id AS CHAR) AS message_id,
                    CAST(a.channel_id AS CHAR) AS channel_id, CAST(a.author_id AS CHAR) AS author_user_id,
                    a.content, CAST(a.created_at AS CHAR) AS created_at, CAST(a.edited_at AS CHAR) AS edited_at,
                    CAST(a.deleted_at AS CHAR) AS deleted_at, CAST(a.expires_at AS CHAR) AS expires_at,
                    CAST(b.message_id AS CHAR) AS reply_message_id,
                    CASE WHEN b.message_id IS NOT NULL THEN 'verified_at_import'
                         WHEN a.reply_to_id IS NOT NULL OR a.reply_to_author IS NOT NULL THEN 'unresolved'
                         ELSE 'none' END AS reply_import_status,
                    CAST(CASE WHEN a.embeds IS NULL OR a.embeds = '' THEN 0
                         WHEN JSON_VALID(a.embeds) THEN NOT (JSON_TYPE(a.embeds) = 'ARRAY' AND JSON_LENGTH(a.embeds) = 0)
                         ELSE 1 END AS CHAR) AS had_unverified_embeds
             FROM candidates a LEFT JOIN candidates b ON a.guild_id = b.guild_id AND a.channel_id = b.channel_id
                    AND a.reply_to_id = b.message_id AND a.reply_to_author = b.author_id AND a.message_id <> b.message_id
                    AND (b.expires_at IS NULL OR b.expires_at > @noctis_replay_as_of)
             WHERE a.expires_at IS NULL OR a.expires_at > @noctis_replay_as_of
             ORDER BY a.guild_id, a.message_id, a.channel_id LIMIT ? OFFSET ?"
        ),
        keys: &["guild_id", "message_id"],
        fields: &[
            ("guild_id", Snowflake),
            ("message_id", Snowflake),
            ("channel_id", Snowflake),
            ("author_user_id", Snowflake),
            ("content", Text),
            ("created_at", Timestamp),
            ("edited_at", OptionalTimestamp),
            ("deleted_at", OptionalTimestamp),
            ("expires_at", OptionalTimestamp),
            ("reply_message_id", OptionalSnowflake),
            ("reply_import_status", Text),
            ("had_unverified_embeds", Boolean),
        ],
    },
    Dataset {
        source: "archived_attachments",
        target: "archived_attachments",
        query: concat!(
            media_candidates!(),
            "SELECT CAST(guild_id AS CHAR) AS guild_id, CAST(message_id AS CHAR) AS message_id,
                    CAST(channel_id AS CHAR) AS channel_id, CAST(attachment_id AS CHAR) AS attachment_id,
                    CAST(author_id AS CHAR) AS author_user_id, filename, content_type,
                    CAST(size AS CHAR) AS byte_size, CAST(stored AS CHAR) AS source_stored,
                    CAST(is_image AS CHAR) AS is_image, CAST(created_at AS CHAR) AS created_at,
                    CAST(expires_at AS CHAR) AS expires_at,
                    CASE WHEN stored = 1 THEN CONCAT('./attachments/', attachment_id) END AS media_key
             FROM retained WHERE ", media_scope!(), " ORDER BY guild_id, attachment_id LIMIT ? OFFSET ?"
        ),
        keys: &["guild_id", "attachment_id"],
        fields: &[
            ("guild_id", Snowflake),
            ("message_id", Snowflake),
            ("channel_id", Snowflake),
            ("attachment_id", Snowflake),
            ("author_user_id", Snowflake),
            ("filename", Text),
            ("content_type", OptionalText),
            ("byte_size", Bigint),
            ("source_stored", Boolean),
            ("is_image", Boolean),
            ("created_at", Timestamp),
            ("expires_at", OptionalTimestamp),
            ("media_key", OptionalText),
        ],
    },
    Dataset {
        source: "message_cache",
        target: "noctis_guild_message_cache",
        query: concat!(
            archive_policy!("message_cache_days", "message_cache", preview_scope!()),
            "SELECT CAST(guild_id AS CHAR) AS guild_id, CAST(channel_id AS CHAR) AS channel_id,
                    CAST(message_id AS CHAR) AS message_id, CAST(author_id AS CHAR) AS author_user_id,
                    content_preview, CAST(deleted AS CHAR) AS deleted, CAST(edited_at AS CHAR) AS edited_at,
                    CAST(created_at AS CHAR) AS created_at, CAST(updated_at AS CHAR) AS updated_at,
                    CAST(expires_at AS CHAR) AS expires_at
             FROM candidates WHERE expires_at IS NULL OR expires_at > @noctis_replay_as_of
             ORDER BY guild_id, channel_id, message_id LIMIT ? OFFSET ?"
        ),
        keys: &["guild_id", "channel_id", "message_id"],
        fields: &[
            ("guild_id", Snowflake),
            ("channel_id", Snowflake),
            ("message_id", Snowflake),
            ("author_user_id", Snowflake),
            ("content_preview", OptionalText),
            ("deleted", Boolean),
            ("edited_at", OptionalTimestamp),
            ("created_at", Timestamp),
            ("updated_at", Timestamp),
            ("expires_at", OptionalTimestamp),
        ],
    },
];
