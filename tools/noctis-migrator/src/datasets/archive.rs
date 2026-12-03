use super::{Dataset, Kind::*};

macro_rules! plain_archive {
    () => {
        "a.guild_id IS NOT NULL AND a.reply_to_id IS NULL AND a.reply_to_author IS NULL
         AND CASE WHEN a.embeds IS NULL OR a.embeds = '' THEN TRUE
                  WHEN JSON_VALID(a.embeds) THEN JSON_TYPE(a.embeds) = 'ARRAY' AND JSON_LENGTH(a.embeds) = 0
                  ELSE FALSE END"
    };
}

macro_rules! preview_scope {
    () => {
        "a.guild_id IS NOT NULL AND a.author_id IS NOT NULL AND a.author_id > 0"
    };
}

// Keep the residual predicates complementary to the projections.
pub(super) const COUNT_ARCHIVE_RESIDUAL: &str = concat!(
    "SELECT COUNT(*) FROM archived_messages a WHERE a.guild_id IS NOT NULL AND NOT (",
    plain_archive!(),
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
            archive_policy!("archived_messages_days", "archived_messages", plain_archive!()),
            "SELECT CAST(guild_id AS CHAR) AS guild_id, CAST(message_id AS CHAR) AS message_id,
                    CAST(channel_id AS CHAR) AS channel_id, CAST(author_id AS CHAR) AS author_user_id,
                    content, CAST(created_at AS CHAR) AS created_at, CAST(edited_at AS CHAR) AS edited_at,
                    CAST(deleted_at AS CHAR) AS deleted_at, CAST(expires_at AS CHAR) AS expires_at
             FROM candidates WHERE expires_at IS NULL OR expires_at > @noctis_replay_as_of
             ORDER BY guild_id, message_id LIMIT ? OFFSET ?"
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
