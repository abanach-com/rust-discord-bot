use std::time::Duration;

use anyhow::{Result, ensure};
use serenity::all::{
    ChannelType, Context, CreateAllowedMentions, CreateMessage, EditThread, GuildChannel, GuildId,
    Message, PermissionOverwriteType, Permissions, RoleId, UserId,
};
use sqlx::{PgPool, Postgres, Transaction};

use crate::AppState;

use super::noctis_community::{discord_channel, snowflake};

#[derive(sqlx::FromRow)]
struct Case {
    guild_id: String,
    case_id: i64,
    user_id: String,
    channel_id: String,
    parent_id: String,
}

const SELECT_CASE: &str =
    "SELECT t.guild_id, t.legacy_id AS case_id, t.user_id, t.channel_id,
            COALESCE(native.config->>'staff_channel_id', settings.config->>'staff_channel_id') AS parent_id
     FROM modmail_threads t JOIN modmail_settings settings USING (guild_id)
     LEFT JOIN guild_module_settings native ON native.guild_id = t.guild_id AND native.module_id = 'modmail'
     WHERE t.status = 'open' AND t.channel_id IS NOT NULL AND COALESCE(native.enabled, true)
       AND settings.config->'compatibility_enabled' = 'true'::JSONB
       AND (settings.config->'enabled' IS NULL OR settings.config->'enabled' = 'true'::JSONB)
       AND COALESCE(native.config->>'staff_channel_id', settings.config->>'staff_channel_id') IS NOT NULL";

async fn dm_case(
    pool: &PgPool,
    user: &str,
    scope: Option<&str>,
    thread: Option<&str>,
) -> Result<Option<Case>> {
    let cases: Vec<Case> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECT_CASE} AND t.user_id = $1 AND ($2::TEXT IS NULL OR t.guild_id = $2)
           AND ($3::TEXT IS NULL OR t.channel_id = $3)
           AND ($2 IS NOT NULL OR 1 = (
               SELECT COUNT(*) FROM modmail_threads candidate
               WHERE candidate.user_id = $1 AND candidate.status = 'open'
           ))
         ORDER BY t.created_at DESC LIMIT 2"
    )))
    .bind(user)
    .bind(scope)
    .bind(thread)
    .fetch_all(pool)
    .await?;
    Ok(if cases.len() == 1 {
        cases.into_iter().next()
    } else {
        None
    })
}

async fn staff_case(pool: &PgPool, guild: &str, channel: &str) -> Result<Option<Case>> {
    let cases: Vec<Case> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECT_CASE} AND t.guild_id = $1 AND t.channel_id = $2 ORDER BY t.created_at DESC LIMIT 2"
    )))
    .bind(guild)
    .bind(channel)
    .fetch_all(pool)
    .await?;
    Ok(if cases.len() == 1 {
        cases.into_iter().next()
    } else {
        None
    })
}

fn addressed_dm(text: &str) -> Option<(Option<String>, Option<String>, &str)> {
    if !text.starts_with('!') {
        return Some((None, None, text));
    }
    let text = text.strip_prefix("!modmail ")?;
    let (guild, rest) = word(text.trim_start())?;
    snowflake(guild).ok()?;
    let (thread, content) = word(rest)?;
    snowflake(thread).ok()?;
    Some((Some(guild.to_owned()), Some(thread.to_owned()), content))
}

fn word(text: &str) -> Option<(&str, &str)> {
    let (head, tail) = text.split_once(char::is_whitespace)?;
    Some((head, tail.trim_start()))
}

fn outbound(body: impl Into<String>) -> CreateMessage {
    CreateMessage::new()
        .content(body)
        .allowed_mentions(CreateAllowedMentions::new())
}

async fn target(ctx: &Context, case: &Case) -> Result<(GuildChannel, GuildChannel)> {
    let parent = discord_channel(ctx, &case.guild_id, &case.parent_id).await?;
    ensure!(
        parent.kind == ChannelType::Text
            && parent.permission_overwrites.iter().any(|entry| {
                entry.kind == PermissionOverwriteType::Role(RoleId::new(parent.guild_id.get()))
                    && entry.deny.contains(Permissions::VIEW_CHANNEL)
            }),
        "Modmail requires an explicitly restricted staff channel"
    );
    let thread = discord_channel(ctx, &case.guild_id, &case.channel_id).await?;
    ensure!(
        thread.parent_id == Some(parent.id)
            && thread.kind == ChannelType::PrivateThread
            && thread
                .thread_metadata
                .as_ref()
                .is_some_and(|metadata| !metadata.archived && !metadata.locked),
        "Modmail case is not an active private thread in the configured staff channel"
    );
    Ok((parent, thread))
}

async fn lock_open(tx: &mut Transaction<'_, Postgres>, case: &Case) -> Result<bool> {
    Ok(sqlx::query_scalar::<_, i64>(
        "SELECT legacy_id FROM modmail_threads
         WHERE guild_id = $1 AND legacy_id = $2 AND user_id = $3 AND channel_id = $4 AND status = 'open'
         FOR UPDATE",
    ).bind(&case.guild_id).bind(case.case_id).bind(&case.user_id).bind(&case.channel_id)
      .fetch_optional(&mut **tx).await?.is_some())
}

async fn record(
    tx: &mut Transaction<'_, Postgres>,
    case: &Case,
    actor: UserId,
    body: &str,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO modmail_messages (guild_id, legacy_id, thread_id, author_user_id, body)
         VALUES ($1, -nextval('noctis_community_runtime_id'), $2, $3, $4)",
    )
    .bind(&case.guild_id)
    .bind(case.case_id)
    .bind(actor.to_string())
    .bind(body)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(super) async fn handle_dm(
    ctx: &Context,
    state: &AppState,
    pool: &PgPool,
    message: &Message,
) -> Result<bool> {
    let Some((explicit_guild, thread, body)) = addressed_dm(&message.content) else {
        return Ok(false);
    };
    if body.trim().is_empty() || body.chars().count() > 1800 {
        return Ok(false);
    }
    let dev = state.config.discord_dev_guild_id.map(|id| id.to_string());
    if let (Some(dev), Some(explicit)) = (&dev, &explicit_guild)
        && dev != explicit
    {
        return Ok(false);
    }
    let user = message.author.id.to_string();
    let scope = explicit_guild.as_deref().or(dev.as_deref());
    let Some(case) = dm_case(pool, &user, scope, thread.as_deref()).await? else {
        return Ok(false);
    };
    if !state
        .rate_limiter
        .check_action("modmail_ingress", &user, None)
        .allowed
    {
        return Ok(true);
    }
    let guild_id = GuildId::new(snowflake(&case.guild_id)?);
    let mut tx = pool.begin().await?;
    if !lock_open(&mut tx, &case).await? {
        return Ok(true);
    }
    tokio::time::timeout(Duration::from_secs(8), async {
        guild_id.member(&ctx.http, message.author.id).await?;
        let (_, target) = target(ctx, &case).await?;
        target.id.send_message(&ctx.http, outbound(body)).await?;
        Ok::<(), anyhow::Error>(())
    })
    .await??;
    record(&mut tx, &case, message.author.id, body).await?;
    tx.commit().await?;
    message
        .channel_id
        .send_message(
            &ctx.http,
            outbound("Your message was delivered to Modmail."),
        )
        .await?;
    Ok(true)
}

enum StaffOperation<'a> {
    Reply(&'a str),
    Close,
}

fn staff_operation(command: &str) -> Option<StaffOperation<'_>> {
    let command = command.strip_prefix("!modmail ")?;
    if command.trim() == "close" {
        return Some(StaffOperation::Close);
    }
    let (head, body) = word(command)?;
    (head == "reply" && !body.trim().is_empty() && body.chars().count() <= 1800)
        .then_some(StaffOperation::Reply(body))
}

pub(super) async fn handle_staff(
    ctx: &Context,
    state: &AppState,
    pool: &PgPool,
    guild_id: GuildId,
    message: &Message,
) -> Result<bool> {
    let Some(operation) = staff_operation(&message.content) else {
        return Ok(false);
    };
    let Some(case) =
        staff_case(pool, &guild_id.to_string(), &message.channel_id.to_string()).await?
    else {
        return Ok(false);
    };
    if !state
        .rate_limiter
        .check_action(
            "modmail_staff",
            &message.author.id.to_string(),
            Some(&case.guild_id),
        )
        .allowed
    {
        return Ok(true);
    }

    let mut tx = pool.begin().await?;
    if !lock_open(&mut tx, &case).await? {
        return Ok(true);
    }
    let receipt = tokio::time::timeout(Duration::from_secs(8), async {
        let (parent, thread) = target(ctx, &case).await?;
        let guild = guild_id.to_partial_guild(&ctx.http).await?;
        let actor = guild_id.member(&ctx.http, message.author.id).await?;
        let permissions = super::scheduler::calculate_effective_channel_permissions(
            &guild,
            &actor.roles,
            actor.user.id,
            &parent,
        );
        ensure!(
            permissions.contains(Permissions::VIEW_CHANNEL | Permissions::MANAGE_THREADS),
            "Modmail staff require Manage Threads in the configured parent"
        );
        match operation {
            StaffOperation::Reply(body) => {
                let recipient = guild_id
                    .member(&ctx.http, UserId::new(snowflake(&case.user_id)?))
                    .await?;
                recipient
                    .user
                    .direct_message(&ctx.http, outbound(body))
                    .await?;
                record(&mut tx, &case, message.author.id, body).await?;
                Ok("Modmail reply delivered.")
            }
            StaffOperation::Close => {
                thread
                    .id
                    .edit_thread(&ctx.http, EditThread::new().archived(true).locked(true))
                    .await?;
                sqlx::query(
                    "UPDATE modmail_threads SET status = 'closed', closed_at = NOW()
                    WHERE guild_id = $1 AND legacy_id = $2",
                )
                .bind(&case.guild_id)
                .bind(case.case_id)
                .execute(&mut *tx)
                .await?;
                Ok("Modmail case closed.")
            }
        }
    })
    .await??;
    tx.commit().await?;
    if matches!(operation, StaffOperation::Reply(_)) {
        message
            .channel_id
            .send_message(&ctx.http, outbound(receipt))
            .await?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "requires the isolated M-05 PostgreSQL fixture"]
    async fn database_modmail_selects_only_authorized_open_case_and_records_transcript() {
        let pool = crate::discord::noctis_community::test_pool().await;
        sqlx::query(
            "INSERT INTO modmail_settings (guild_id, config) VALUES
              ('5114', '{\"compatibility_enabled\": true, \"staff_channel_id\": \"11\"}'),
              ('5115', '{\"compatibility_enabled\": true, \"staff_channel_id\": \"12\"}');
            ",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO modmail_threads (guild_id,user_id,legacy_id,channel_id,status) VALUES
             ('5114','21', 3,'13','open'), ('5115','21', 3,'14','open'), ('5114','22',4,'15','closed')",
        ).execute(&pool).await.unwrap();
        assert!(dm_case(&pool, "21", None, None).await.unwrap().is_none());
        assert!(
            dm_case(&pool, "21", Some("5114"), Some("14"))
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            dm_case(&pool, "22", Some("5114"), None)
                .await
                .unwrap()
                .is_none()
        );
        let case = staff_case(&pool, "5114", "13").await.unwrap().unwrap();
        assert_eq!(case.user_id, "21");
        let mut tx = pool.begin().await.unwrap();
        assert!(lock_open(&mut tx, &case).await.unwrap());
        record(&mut tx, &case, UserId::new(21), "Synthetic reply")
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let body: String = sqlx::query_scalar(
            "SELECT body FROM modmail_messages WHERE guild_id = '5114' AND thread_id = 3",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(body, "Synthetic reply");
        assert!(staff_case(&pool, "5115", "13").await.unwrap().is_none());
    }

    #[test]
    fn private_routing_requires_an_explicit_guild_and_thread_together() {
        assert_eq!(
            addressed_dm("A plain reply"),
            Some((None, None, "A plain reply"))
        );
        assert_eq!(
            addressed_dm("!modmail 41 42 A reply"),
            Some((Some("41".into()), Some("42".into()), "A reply"))
        );
        assert_eq!(addressed_dm("!modmail 41 Open this case"), None);
        assert!(matches!(
            staff_operation("!modmail reply Plain response"),
            Some(StaffOperation::Reply("Plain response"))
        ));
        assert!(matches!(
            staff_operation("!modmail close"),
            Some(StaffOperation::Close)
        ));
    }
}
