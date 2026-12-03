use anyhow::Result;
use serde_json::Value;
use serenity::all::{
    ChannelType, Context, CreateAllowedMentions, CreateEmbed, CreateMessage, GuildId,
};
use sqlx::PgPool;

use super::noctis_community::discord_channel;

#[derive(Clone, Copy)]
pub(super) enum Lane {
    Member,
    Voice,
    Role,
    Message,
    Server,
}

impl Lane {
    const fn key(self) -> &'static str {
        match self {
            Self::Member => "member_channel_id",
            Self::Voice => "voice_channel_id",
            Self::Role => "role_channel_id",
            Self::Message => "message_channel_id",
            Self::Server => "server_channel_id",
        }
    }
}

fn configured_channel(config: &Value, lane: Lane) -> Option<&str> {
    let flag = |key| {
        config.get(key).is_some_and(|value| {
            value.as_bool() == Some(true) || matches!(value.as_str(), Some("true" | "1"))
        })
    };
    let enabled = config
        .get("probot_enabled")
        .and_then(Value::as_bool)
        .unwrap_or_else(|| flag("enabled"));
    if !enabled || matches!(lane, Lane::Message) && !flag("log_message_events") {
        return None;
    }
    config[lane.key()]
        .as_str()
        .filter(|value| !value.is_empty() && *value != "0")
}

async fn load_config(pool: &PgPool, guild_id: &str) -> Result<Value> {
    Ok(sqlx::query_scalar(
        "SELECT CASE WHEN native.enabled IS FALSE THEN '{}'::JSONB
                     ELSE COALESCE(legacy.config, '{}'::JSONB) || COALESCE(native.config, '{}'::JSONB) END
         FROM (SELECT $1::TEXT AS guild_id) AS target
         LEFT JOIN logging_settings AS legacy USING (guild_id)
         LEFT JOIN guild_module_settings AS native
           ON native.guild_id = target.guild_id AND native.module_id = 'logging'",
    )
    .bind(guild_id)
    .fetch_one(pool)
    .await?)
}

async fn destination(pool: &PgPool, guild_id: &str, lane: Lane) -> Result<Option<String>> {
    let config = load_config(pool, guild_id).await?;
    Ok(configured_channel(&config, lane).map(str::to_owned))
}

async fn deliver(
    ctx: &Context,
    guild_id: &str,
    channel_id: &str,
    title: &str,
    details: String,
) -> Result<()> {
    let target = discord_channel(ctx, guild_id, channel_id).await?;
    if !matches!(target.kind, ChannelType::Text | ChannelType::News) {
        return Ok(());
    }
    target
        .id
        .send_message(
            &ctx.http,
            CreateMessage::new()
                .embed(CreateEmbed::new().title(title).description(details))
                .allowed_mentions(CreateAllowedMentions::new()),
        )
        .await?;
    Ok(())
}

pub(super) async fn emit(
    ctx: &Context,
    pool: &PgPool,
    guild_id: GuildId,
    lane: Lane,
    title: &str,
    details: String,
) -> Result<()> {
    let guild_id = guild_id.to_string();
    let Some(channel) = destination(pool, &guild_id, lane).await? else {
        return Ok(());
    };
    deliver(ctx, &guild_id, &channel, title, details).await
}

pub(super) enum Snapshot {
    Role,
    Guild,
    Channel,
    Member,
}

impl Snapshot {
    fn queries(&self) -> (&'static str, &'static str) {
        match self {
            Self::Role => (
                "SELECT state FROM logging_role_state WHERE guild_id = $1 AND role_id = $2 FOR UPDATE",
                "INSERT INTO logging_role_state (guild_id, role_id, state) VALUES ($1, $2, $3)
                 ON CONFLICT (guild_id, role_id) DO UPDATE SET state = EXCLUDED.state, updated_at = NOW()",
            ),
            Self::Guild => (
                "SELECT state FROM logging_guild_state WHERE guild_id = $1 AND guild_id = $2 FOR UPDATE",
                "INSERT INTO logging_guild_state (guild_id, state)
                 SELECT $1, $3 WHERE $1::TEXT = $2
                 ON CONFLICT (guild_id) DO UPDATE SET state = EXCLUDED.state, updated_at = NOW()",
            ),
            Self::Channel => (
                "SELECT state FROM logging_channel_state WHERE guild_id = $1 AND channel_id = $2 FOR UPDATE",
                "INSERT INTO logging_channel_state (guild_id, channel_id, state) VALUES ($1, $2, $3)
                 ON CONFLICT (guild_id, channel_id) DO UPDATE SET state = EXCLUDED.state, updated_at = NOW()",
            ),
            Self::Member => (
                "SELECT state FROM logging_member_state WHERE guild_id = $1 AND user_id = $2 FOR UPDATE",
                "INSERT INTO logging_member_state (guild_id, user_id, state) VALUES ($1, $2, $3)
                 ON CONFLICT (guild_id, user_id) DO UPDATE SET state = EXCLUDED.state, updated_at = NOW()",
            ),
        }
    }

    fn lane(&self) -> Lane {
        match self {
            Self::Role => Lane::Role,
            Self::Guild | Self::Channel => Lane::Server,
            Self::Member => Lane::Member,
        }
    }

    fn title(&self) -> &'static str {
        match self {
            Self::Role => "Role updated",
            Self::Guild => "Server updated",
            Self::Channel => "Channel updated",
            Self::Member => "Member updated",
        }
    }
}

pub(super) async fn record_change(
    ctx: &Context,
    pool: &PgPool,
    guild_id: GuildId,
    snapshot: Snapshot,
    subject: String,
    next: Value,
) -> Result<()> {
    let guild = guild_id.to_string();
    let Some(destination) = destination(pool, &guild, snapshot.lane()).await? else {
        return Ok(());
    };
    let (select, update) = snapshot.queries();
    let mut tx = pool.begin().await?;
    let previous: Option<Value> = sqlx::query_scalar(select)
        .bind(&guild)
        .bind(&subject)
        .fetch_optional(&mut *tx)
        .await?;
    let changes = previous
        .as_ref()
        .map(|previous| changed_fields(previous, &next))
        .unwrap_or_default();
    if previous.as_ref() != Some(&next) {
        sqlx::query(update)
            .bind(&guild)
            .bind(&subject)
            .bind(next)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    if !changes.is_empty() {
        deliver(
            ctx,
            &guild,
            &destination,
            snapshot.title(),
            format!("Object `{subject}`\nChanged fields: {}", changes.join(", ")),
        )
        .await?;
    }
    Ok(())
}

fn changed_fields(previous: &Value, next: &Value) -> Vec<String> {
    next.as_object()
        .into_iter()
        .flatten()
        .filter(|(key, value)| previous.get(key).is_some_and(|old| old != *value))
        .map(|(key, _)| key.to_owned())
        .collect()
}

async fn archive_enabled(pool: &PgPool, guild_id: &str, channel_id: &str) -> Result<bool> {
    let config = load_config(pool, guild_id).await?;
    Ok(config["archive_enabled"].as_bool() == Some(true)
        && config["archive_channel_ids"]
            .as_array()
            .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(channel_id))))
}

pub(super) async fn archive_message(
    pool: &PgPool,
    guild_id: GuildId,
    message: &serenity::all::Message,
) -> Result<()> {
    let guild_id = guild_id.to_string();
    let channel_id = message.channel_id.to_string();
    if !archive_enabled(pool, &guild_id, &channel_id).await? {
        return Ok(());
    }

    let mut tx = pool.begin().await?;
    let inserted = sqlx::query(
        "INSERT INTO archived_messages
            (guild_id, message_id, channel_id, author_user_id, content, created_at, expires_at)
         VALUES ($1, $2, $3, $4, $5, to_timestamp($6::BIGINT), NOW() + INTERVAL '14 days')
         ON CONFLICT DO NOTHING",
    )
    .bind(&guild_id)
    .bind(message.id.to_string())
    .bind(&channel_id)
    .bind(message.author.id.to_string())
    .bind(message.content.chars().take(4000).collect::<String>())
    .bind(message.timestamp.unix_timestamp())
    .execute(&mut *tx)
    .await?;
    if inserted.rows_affected() != 0 {
        upsert_attachments(
            &mut tx,
            &guild_id,
            &message.id.to_string(),
            &message.attachments,
        )
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

pub(super) async fn archive_edit(
    pool: &PgPool,
    guild_id: GuildId,
    event: &serenity::all::MessageUpdateEvent,
) -> Result<()> {
    let guild_id = guild_id.to_string();
    let channel_id = event.channel_id.to_string();
    let message_id = event.id.to_string();
    if !archive_enabled(pool, &guild_id, &channel_id).await? {
        return Ok(());
    }

    let mut tx = pool.begin().await?;
    let updated = sqlx::query(
        "UPDATE archived_messages SET content = COALESCE($4, content), edited_at = to_timestamp($5::BIGINT)
         WHERE guild_id = $1 AND channel_id = $2 AND message_id = $3
           AND deleted_at IS NULL AND (expires_at IS NULL OR expires_at > NOW())
           AND (edited_at IS NULL OR edited_at <= to_timestamp($5::BIGINT))",
    )
    .bind(&guild_id)
    .bind(&channel_id)
    .bind(&message_id)
    .bind(event.content.as_ref().map(|text| text.chars().take(4000).collect::<String>()))
    .bind(event.edited_timestamp.map_or_else(|| crate::datetime::Timestamp::now().as_second(), |ts| ts.unix_timestamp()))
    .execute(&mut *tx)
    .await?;
    if updated.rows_affected() != 0
        && let Some(attachments) = &event.attachments
    {
        let retained: Vec<String> = attachments.iter().map(|file| file.id.to_string()).collect();
        sqlx::query(
            "DELETE FROM archived_attachments WHERE guild_id = $1 AND message_id = $2
               AND NOT (attachment_id = ANY($3::TEXT[]))",
        )
        .bind(&guild_id)
        .bind(&message_id)
        .bind(&retained)
        .execute(&mut *tx)
        .await?;
        upsert_attachments(&mut tx, &guild_id, &message_id, attachments).await?;
    }
    tx.commit().await?;
    Ok(())
}

async fn upsert_attachments(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    guild_id: &str,
    message_id: &str,
    attachments: &[serenity::all::Attachment],
) -> Result<()> {
    for attachment in attachments.iter().take(10) {
        sqlx::query(
            "INSERT INTO archived_attachments
               (guild_id, message_id, attachment_id, author_user_id, filename, content_type, byte_size, expires_at)
             SELECT guild_id, message_id, $3, author_user_id, $4, $5, $6, expires_at
             FROM archived_messages WHERE guild_id = $1 AND message_id = $2
             ON CONFLICT (guild_id, attachment_id) DO UPDATE SET
               filename = EXCLUDED.filename, content_type = EXCLUDED.content_type,
               byte_size = EXCLUDED.byte_size
             WHERE archived_attachments.message_id = EXCLUDED.message_id
               AND archived_attachments.channel_id IS NULL",
        )
        .bind(guild_id)
        .bind(message_id)
        .bind(attachment.id.to_string())
        .bind(attachment.filename.chars().take(255).collect::<String>())
        .bind(attachment.content_type.as_ref().map(|value| value.chars().take(100).collect::<String>()))
        .bind(i64::from(attachment.size))
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

pub(super) async fn mark_deleted(
    pool: &PgPool,
    guild: GuildId,
    channel: serenity::all::ChannelId,
    message: serenity::all::MessageId,
) -> Result<()> {
    let guild_id = guild.to_string();
    let channel_id = channel.to_string();
    if archive_enabled(pool, &guild_id, &channel_id).await? {
        sqlx::query(
            "UPDATE archived_messages SET deleted_at = NOW()
             WHERE guild_id = $1 AND channel_id = $2 AND message_id = $3
               AND deleted_at IS NULL AND (expires_at IS NULL OR expires_at > NOW())",
        )
        .bind(guild_id)
        .bind(channel_id)
        .bind(message.to_string())
        .execute(pool)
        .await?;
    }
    Ok(())
}

pub(super) async fn expire_archive(pool: &PgPool, scope: Option<GuildId>) -> Result<()> {
    sqlx::query(
        "DELETE FROM archived_messages WHERE (guild_id, message_id) IN (
            SELECT guild_id, message_id FROM archived_messages WHERE expires_at <= NOW()
              AND ($1::TEXT IS NULL OR guild_id = $1)
            ORDER BY expires_at LIMIT 1000 FOR UPDATE SKIP LOCKED
         )",
    )
    .bind(scope.map(|guild| guild.to_string()))
    .execute(pool)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[tokio::test]
    #[ignore = "requires the isolated M-05 PostgreSQL fixture"]
    async fn database_archive_requires_channel_opt_in_and_expiry_is_tenant_scoped() {
        let pool = super::super::noctis_community::test_pool().await;
        sqlx::query("INSERT INTO logging_settings (guild_id, config) VALUES ($1, $2)")
            .bind("5103")
            .bind(json!({"archive_enabled": true, "archive_channel_ids": ["12"]}))
            .execute(&pool)
            .await
            .unwrap();
        assert!(archive_enabled(&pool, "5103", "12").await.unwrap());
        assert!(!archive_enabled(&pool, "5103", "13").await.unwrap());
        assert!(!archive_enabled(&pool, "5104", "12").await.unwrap());

        sqlx::query(
            "INSERT INTO archived_messages
               (guild_id, message_id, channel_id, author_user_id, created_at, expires_at)
             VALUES ('5103', '14', '12', '1', NOW(), NOW() - INTERVAL '1 second'),
                    ('5104', '15', '12', '1', NOW(), NOW() - INTERVAL '1 second')",
        )
        .execute(&pool)
        .await
        .unwrap();
        expire_archive(&pool, Some(GuildId::new(5103)))
            .await
            .unwrap();
        let remaining: Vec<String> = sqlx::query_scalar(
            "SELECT guild_id FROM archived_messages WHERE guild_id IN ('5103', '5104')",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(remaining, ["5104"]);
    }

    #[tokio::test]
    #[ignore = "requires the isolated M-05 PostgreSQL fixture"]
    async fn database_archive_edit_preserves_verified_files_until_removed() {
        let pool = super::super::noctis_community::test_pool().await;
        sqlx::raw_sql(
            r#"INSERT INTO logging_settings (guild_id, config)
                 VALUES ('5117', '{"archive_enabled":true,"archive_channel_ids":["12"]}');
               INSERT INTO archived_messages
                 (guild_id, message_id, channel_id, author_user_id, created_at, expires_at)
                 VALUES ('5117', '14', '12', '1', NOW(), NOW() + interval '2 days');
               INSERT INTO archived_attachments
                 (guild_id, message_id, channel_id, author_user_id, attachment_id, filename,
                  byte_size, actual_byte_size, media_key, source_stored, media_bytes, media_sha256,
                  manifest_sha256, expires_at)
                 SELECT guild_id, message_id, channel_id, author_user_id, '15', 'original.bin',
                        90, 5, './attachments/15', true, 'bytes'::bytea, sha256('bytes'::bytea),
                        sha256('manifest'::bytea), expires_at - interval '1 day' FROM archived_messages
                 WHERE guild_id = '5117' AND message_id = '14';"#,
        ).execute(&pool).await.unwrap();
        let file = |id| {
            json!({"id": id, "filename": "current.bin", "size": 20,
            "url": "https://example.invalid/file", "proxy_url": "https://example.invalid/file"})
        };
        let edit = |attachments| {
            serde_json::from_value(json!({
                "id": "14", "channel_id": "12", "guild_id": "5117", "attachments": attachments
            }))
            .unwrap()
        };
        archive_edit(
            &pool,
            GuildId::new(5117),
            &edit(vec![file("15"), file("16")]),
        )
        .await
        .unwrap();
        let verified: bool = sqlx::query_scalar(
            "SELECT a.media_bytes IS NOT DISTINCT FROM 'bytes'::bytea AND a.byte_size = 90
                AND a.actual_byte_size = 5 AND a.filename = 'original.bin'
                AND a.expires_at = m.expires_at - interval '1 day'
             FROM archived_attachments a JOIN archived_messages m USING (guild_id, message_id)
             WHERE a.guild_id = '5117' AND a.attachment_id = '15'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(verified);
        sqlx::query("UPDATE archived_messages SET expires_at = NULL WHERE guild_id = '5117' AND message_id = '14'")
            .execute(&pool).await.unwrap();
        archive_edit(&pool, GuildId::new(5117), &edit(vec![file("16")]))
            .await
            .unwrap();
        let remaining: Vec<String> = sqlx::query_scalar(
            "SELECT attachment_id FROM archived_attachments WHERE guild_id = '5117'",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(remaining, ["16"]);
        archive_edit(&pool, GuildId::new(5117), &edit(vec![]))
            .await
            .unwrap();
        let count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM archived_attachments WHERE guild_id = '5117'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(count, 0);
        mark_deleted(
            &pool,
            GuildId::new(5117),
            serenity::all::ChannelId::new(12),
            serenity::all::MessageId::new(14),
        )
        .await
        .unwrap();
        let deleted: bool = sqlx::query_scalar(
            "SELECT deleted_at IS NOT NULL AND expires_at IS NULL FROM archived_messages
             WHERE guild_id = '5117' AND message_id = '14'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(deleted);
    }

    #[test]
    fn routes_each_event_lane_and_protects_the_message_opt_in() {
        let config = json!({
            "enabled": true, "member_channel_id": "1", "voice_channel_id": "2",
            "role_channel_id": "3", "message_channel_id": "4", "server_channel_id": "5"
        });
        assert_eq!(configured_channel(&config, Lane::Member), Some("1"));
        assert_eq!(configured_channel(&config, Lane::Voice), Some("2"));
        assert_eq!(configured_channel(&config, Lane::Role), Some("3"));
        assert_eq!(configured_channel(&config, Lane::Message), None);
        assert_eq!(configured_channel(&config, Lane::Server), Some("5"));
        let mut config = config;
        config["log_message_events"] = json!(true);
        assert_eq!(configured_channel(&config, Lane::Message), Some("4"));
        config["enabled"] = json!(false);
        assert_eq!(configured_channel(&config, Lane::Member), None);
    }

    #[test]
    fn emits_only_comparable_changed_fields_after_import() {
        let previous = json!({"name": "Before", "position": 3, "old_field": "ignored"});
        let next = json!({"name": "After", "position": 3, "added_field": true});
        assert_eq!(changed_fields(&previous, &next), ["name"]);
        assert!(changed_fields(&Value::Null, &next).is_empty());
    }
}
