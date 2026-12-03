use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use serenity::{
    all::{ChannelId, ChannelType, GuildId, Permissions, UserId},
    builder::EditChannel,
    client::Context,
};
use sqlx::{Postgres, Transaction};

use crate::{AppState, storage::Storage};

use super::{
    host_actions::require_target_permissions, prefix::guild_channel,
    scheduler::DeliveryAccessContext,
};

pub(super) async fn edit_owned_room(
    ctx: &Context,
    state: &AppState,
    guild: GuildId,
    actor: UserId,
    name: Option<&str>,
    user_limit: Option<u8>,
) -> Result<Option<String>> {
    ensure!(
        crate::storage::community_progression::enabled(),
        "TempVoice is disabled"
    );
    let Storage::Postgres(store) = &state.storage else {
        anyhow::bail!("TempVoice requires PostgreSQL");
    };

    let room = current_room(ctx, guild, actor).context("Join your temporary room first")?;
    let access = DeliveryAccessContext::fetch(&ctx.http, guild, actor).await?;
    let channel = guild_channel(&ctx.http, guild, room).await?;
    ensure!(
        channel.kind == ChannelType::Voice,
        "The room is not a voice channel"
    );
    require_target_permissions(
        &access,
        &channel,
        Permissions::CONNECT,
        Permissions::MANAGE_CHANNELS,
    )?;

    let guild_id = guild.to_string();
    let channel_id = room.to_string();
    let owner_id = actor.to_string();
    let mut tx = store.pool().begin().await?;
    ensure!(
        lock_owned_room(&mut tx, &guild_id, &channel_id, &owner_id).await?,
        "Only the owner of a tracked temporary room can edit it"
    );
    ensure!(
        current_room(ctx, guild, actor) == Some(room),
        "The current voice room changed"
    );

    let mut edit = EditChannel::new();
    if let Some(name) = name {
        edit = edit.name(name);
    }
    if let Some(user_limit) = user_limit {
        edit = edit.user_limit(u32::from(user_limit));
    }
    // Keep ownership fixed across the Discord mutation, with a bounded wait.
    let edited = tokio::time::timeout(Duration::from_secs(8), room.edit(&ctx.http, edit))
        .await
        .context("Discord did not confirm the room update")??;

    ensure!(
        persist_room(
            &mut tx,
            &guild_id,
            &channel_id,
            &owner_id,
            &edited.name,
            user_limit
        )
        .await?,
        "The tracked room disappeared"
    );
    tx.commit().await?;
    Ok(Some("Temporary voice room updated.".to_owned()))
}

async fn persist_room(
    tx: &mut Transaction<'_, Postgres>,
    guild: &str,
    channel: &str,
    owner: &str,
    observed_name: &str,
    user_limit: Option<u8>,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(
        "UPDATE temp_voice_channels
         SET name = $4, user_limit = COALESCE($5::integer, user_limit),
             settings = settings || jsonb_strip_nulls(jsonb_build_object('user_limit', $5::integer))
         WHERE guild_id = $1 AND channel_id = $2 AND owner_user_id = $3",
    )
    .bind(guild)
    .bind(channel)
    .bind(owner)
    .bind(observed_name)
    .bind(user_limit.map(i32::from))
    .execute(&mut **tx)
    .await?;
    Ok(result.rows_affected() == 1)
}

fn current_room(ctx: &Context, guild: GuildId, actor: UserId) -> Option<ChannelId> {
    let guild = ctx.cache.guild(guild)?;
    guild.voice_states.get(&actor)?.channel_id
}

async fn lock_owned_room(
    tx: &mut Transaction<'_, Postgres>,
    guild: &str,
    channel: &str,
    owner: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT TRUE FROM temp_voice_channels
         WHERE guild_id = $1 AND channel_id = $2 AND owner_user_id = $3 FOR UPDATE",
    )
    .bind(guild)
    .bind(channel)
    .bind(owner)
    .fetch_optional(&mut **tx)
    .await
    .map(|record| record.unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use super::*;
    use sqlx::postgres::{PgConnectOptions, PgPoolOptions};

    #[tokio::test]
    #[ignore = "requires a dedicated loopback m02_parity_fixture PostgreSQL database"]
    async fn database_noctis_router_keeps_room_edits_and_custom_triggers_tenant_scoped() {
        let url = std::env::var("M02_TEST_DATABASE_URL").expect("set the M-02 fixture URL");
        let options = PgConnectOptions::from_str(&url).unwrap();
        assert_eq!(options.get_host(), "127.0.0.1");
        assert_eq!(options.get_database(), Some("m02_parity_fixture"));
        let pool = PgPoolOptions::new()
            .max_connections(2)
            .connect_with(options)
            .await
            .unwrap();

        sqlx::raw_sql(
            "INSERT INTO temp_voice_creators (guild_id, channel_id)
                 VALUES ('901', '911'), ('902', '922');
             INSERT INTO temp_voice_channels
                 (guild_id, channel_id, creator_channel_id, owner_user_id, name, settings)
                 VALUES ('901', '920', '911', '912', 'Room A', '{\"acl_version\":2}'),
                        ('902', '920', '922', '923', 'Room B', '{}');
             INSERT INTO custom_commands (guild_id, name, definition)
                 VALUES ('901', 'tip', '{\"enabled\":true,\"match_mode\":\"exact\",\"response\":\"A\"}'),
                        ('902', 'tip', '{\"enabled\":true,\"match_mode\":\"exact\",\"response\":\"B\"}'),
                        ('901', 'text', '{\"enabled\":true,\"match_mode\":\"contains\",\"response\":\"C\"}');",
        )
        .execute(&pool).await.unwrap();

        let mut tx = pool.begin().await.unwrap();
        assert!(!lock_owned_room(&mut tx, "902", "920", "912").await.unwrap());
        assert!(
            !persist_room(&mut tx, "902", "920", "912", "Forbidden", Some(1))
                .await
                .unwrap()
        );
        assert!(lock_owned_room(&mut tx, "901", "920", "912").await.unwrap());
        assert!(
            persist_room(&mut tx, "901", "920", "912", "Observed", Some(14))
                .await
                .unwrap()
        );
        assert!(
            persist_room(&mut tx, "901", "920", "912", "Observed again", None)
                .await
                .unwrap()
        );
        let rows: Vec<(String, Option<i64>, serde_json::Value)> = sqlx::query_as(
            "SELECT name, user_limit, settings FROM temp_voice_channels ORDER BY guild_id",
        )
        .fetch_all(&mut *tx)
        .await
        .unwrap();
        assert_eq!(
            rows,
            vec![
                (
                    "Observed again".to_owned(),
                    Some(14),
                    serde_json::json!({"acl_version": 2, "user_limit": 14})
                ),
                ("Room B".to_owned(), None, serde_json::json!({})),
            ]
        );
        tx.rollback().await.unwrap();

        use crate::discord::custom_commands::exact_response;
        assert_eq!(
            exact_response(&pool, "901", "tip")
                .await
                .unwrap()
                .as_deref(),
            Some("A")
        );
        assert_eq!(
            exact_response(&pool, "902", "tip")
                .await
                .unwrap()
                .as_deref(),
            Some("B")
        );
        assert_eq!(exact_response(&pool, "903", "tip").await.unwrap(), None);
        assert_eq!(exact_response(&pool, "901", "text").await.unwrap(), None);
    }
}
