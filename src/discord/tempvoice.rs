use anyhow::{Result, ensure};
use serenity::all::{
    ChannelType, ComponentInteraction, Context, CreateAllowedMentions, CreateChannel,
    CreateInteractionResponse, CreateInteractionResponseMessage, CreateMessage, EditChannel,
    EditInteractionResponse, EditMember, GuildId, MessageFlags, Nonce, PermissionOverwrite,
    PermissionOverwriteType, Permissions, UserId, VoiceState,
};
use sqlx::PgPool;

use super::noctis_community::{discord_channel, guilds, snowflake};

pub(super) const SAVE: &str = "noctis:tempvoice:save";
pub(super) const INFO: &str = "noctis:tempvoice:info";

#[derive(sqlx::FromRow)]
pub(super) struct Creator {
    category_id: Option<String>,
    pub(super) config: serde_json::Value,
    pub(super) default_name: Option<String>,
    pub(super) default_status: Option<String>,
}

pub(super) async fn load_creator<'a>(
    executor: impl sqlx::PgExecutor<'a>,
    guild_id: &str,
    channel_id: &str,
    user_id: &str,
) -> Result<Option<Creator>> {
    Ok(sqlx::query_as(
        "SELECT c.category_id, c.config,
            COALESCE(p.preferences->'creator_names'->>c.channel_id,
                CASE WHEN COALESCE(to_jsonb(p)->>'legacy_creator_channel_id', c.channel_id) = c.channel_id
                     THEN p.name END) AS default_name,
            CASE WHEN COALESCE(to_jsonb(p)->>'legacy_creator_channel_id', c.channel_id) = c.channel_id
                 THEN p.status END AS default_status
         FROM temp_voice_creators c
         LEFT JOIN temp_voice_user_profiles p ON p.guild_id = c.guild_id AND p.user_id = $3
         WHERE c.guild_id = $1 AND c.channel_id = $2 AND c.enabled",
    )
    .bind(guild_id)
    .bind(channel_id)
    .bind(user_id)
    .fetch_optional(executor)
    .await?)
}

pub(super) fn room_name(profile: Option<&str>, template: Option<&str>, username: &str) -> String {
    profile
        .filter(|name| !name.trim().is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            template
                .unwrap_or("{user}'s room")
                .replace("{user}", username)
        })
        .chars()
        .filter(|ch| !ch.is_control())
        .take(100)
        .collect::<String>()
        .trim()
        .to_owned()
}

pub(super) fn owner_permissions(native: bool) -> Permissions {
    let base = Permissions::VIEW_CHANNEL | Permissions::CONNECT | Permissions::SPEAK;
    if native {
        base | Permissions::MANAGE_CHANNELS
    } else {
        base
    }
}

pub(super) async fn voice_changed(
    ctx: &Context,
    pool: &PgPool,
    guild_id: GuildId,
    event: &VoiceState,
) -> Result<()> {
    let Some(creator_id) = event.channel_id else {
        return Ok(());
    };
    if super::tempvoice_acl::redirect_uninvited(ctx, pool, guild_id, creator_id, event.user_id)
        .await?
    {
        restore_imported_controls(ctx, pool, guild_id, creator_id, event.user_id).await?;
        return Ok(());
    }
    let guild = guild_id.to_string();
    let user = event.user_id.to_string();
    let creator_key = creator_id.to_string();

    let creator = load_creator(pool, &guild, &creator_key, &user).await?;
    let Some(creator) = creator else {
        return Ok(());
    };

    let lock = super::companion::get_user_lock(&guild, &user);
    let _guard = lock.lock().await;
    if !still_in_creator(ctx, guild_id, event.user_id, creator_id) {
        return Ok(());
    }

    let current: Vec<String> = sqlx::query_scalar(
        "SELECT channel_id FROM temp_voice_channels
         WHERE guild_id = $1 AND owner_user_id = $2 AND creator_channel_id = $3
         ORDER BY created_at DESC LIMIT 2",
    )
    .bind(&guild)
    .bind(&user)
    .bind(&creator_key)
    .fetch_all(pool)
    .await?;

    for id in current {
        let room = match discord_channel(ctx, &guild, &id).await {
            Ok(room) => room,
            Err(error)
                if error
                    .downcast_ref::<serenity::Error>()
                    .is_some_and(is_unknown_channel) =>
            {
                remove_record(pool, &guild, &id).await?;
                continue;
            }
            Err(error) => return Err(error),
        };
        ensure!(
            room.kind == ChannelType::Voice,
            "saved TempVoice room is not a voice channel"
        );
        if still_in_creator(ctx, guild_id, event.user_id, creator_id) {
            guild_id
                .edit_member(
                    &ctx.http,
                    event.user_id,
                    EditMember::new().voice_channel(room.id),
                )
                .await?;
        }
        return Ok(());
    }

    let member = match event.member.as_ref() {
        Some(member) => member.clone(),
        None => guild_id.member(&ctx.http, event.user_id).await?,
    };
    if member.user.bot {
        return Ok(());
    }
    let source = discord_channel(ctx, &guild, &creator_key).await?;
    ensure!(
        source.kind == ChannelType::Voice,
        "TempVoice creator is not a voice channel"
    );

    let mut overwrites = source.permission_overwrites.clone();
    let parent = match creator.category_id.as_deref() {
        Some(id) => {
            let category = discord_channel(ctx, &guild, id).await?;
            ensure!(
                category.kind == ChannelType::Category,
                "TempVoice destination is not a category"
            );
            // Preserve the destination category restrictions if configuration explicitly selects one.
            overwrites = category.permission_overwrites;
            Some(category.id)
        }
        None => source.parent_id,
    };
    let owner = PermissionOverwriteType::Member(event.user_id);
    overwrites.retain(|entry| entry.kind != owner);
    let native = creator.config["owner_native_admin"]
        .as_bool()
        .unwrap_or(false);
    overwrites.push(PermissionOverwrite {
        kind: owner,
        allow: owner_permissions(native),
        deny: Permissions::empty(),
    });

    let mut name = room_name(
        creator.default_name.as_deref(),
        creator.config["default_name"].as_str(),
        member.display_name(),
    );
    if name.is_empty() {
        name = "Temporary room".into();
    }
    let mut builder = CreateChannel::new(&name)
        .kind(ChannelType::Voice)
        .permissions(overwrites);
    if let Some(parent) = parent {
        builder = builder.category(parent);
    }
    if let Some(limit) = creator.config["default_user_limit"].as_u64() {
        builder = builder.user_limit(limit.min(99) as u32);
    }
    if !still_in_creator(ctx, guild_id, event.user_id, creator_id) {
        return Ok(());
    }
    let room = guild_id.create_channel(&ctx.http, builder).await?;
    let stored = sqlx::query(
        "INSERT INTO temp_voice_channels
           (guild_id, channel_id, creator_channel_id, owner_user_id, name, status, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, NOW() + INTERVAL '10 minutes')",
    )
    .bind(&guild)
    .bind(room.id.to_string())
    .bind(&creator_key)
    .bind(&user)
    .bind(&name)
    .bind(&creator.default_status)
    .execute(pool)
    .await;
    if let Err(error) = stored {
        // A failed INSERT can be ambiguous. Cleanup will find a committed row
        // after a disconnect. Only a known constraint rejection is safe to undo.
        if error.as_database_error().is_some() {
            let _ = room.id.delete(&ctx.http).await;
        }
        return Err(error.into());
    }

    if let Some(status) = creator
        .default_status
        .as_deref()
        .filter(|status| !status.trim().is_empty())
    {
        let status = status
            .chars()
            .filter(|ch| !ch.is_control())
            .take(160)
            .collect::<String>();
        if let Err(error) = room
            .id
            .edit(&ctx.http, EditChannel::new().status(status))
            .await
        {
            tracing::warn!(%error, "could not restore TempVoice status");
        }
    }
    if still_in_creator(ctx, guild_id, event.user_id, creator_id) {
        guild_id
            .edit_member(
                &ctx.http,
                event.user_id,
                EditMember::new().voice_channel(room.id),
            )
            .await?;
    }
    if creator.config["interface_enabled"]
        .as_bool()
        .unwrap_or(true)
        && let Err(error) = publish_controls(ctx, pool, &room, event.user_id, false).await
    {
        tracing::warn!(%error, "could not deliver TempVoice controls");
    }

    Ok(())
}

async fn restore_imported_controls(
    ctx: &Context,
    pool: &PgPool,
    guild: GuildId,
    channel: serenity::all::ChannelId,
    user: UserId,
) -> Result<()> {
    let enabled: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM temp_voice_channels r JOIN temp_voice_creators c
              ON (c.guild_id, c.channel_id) = (r.guild_id, r.creator_channel_id)
         WHERE r.guild_id = $1 AND r.channel_id = $2 AND r.owner_user_id = $3
           AND c.enabled AND c.legacy_id IS NOT NULL
           AND c.config->'restore_imported_controls' = 'true'::JSONB
           AND c.config->'interface_enabled' IS DISTINCT FROM 'false'::JSONB
           AND NOT (r.settings ?| ARRAY['controls_message_id', 'controls_pending']))",
    )
    .bind(guild.to_string())
    .bind(channel.to_string())
    .bind(user.to_string())
    .fetch_one(pool)
    .await?;
    if enabled && super::tempvoice_acl::is_in(ctx, guild, user, channel) {
        let room = discord_channel(ctx, &guild.to_string(), &channel.to_string()).await?;
        publish_controls(ctx, pool, &room, user, true).await?;
    }
    Ok(())
}

async fn publish_controls(
    ctx: &Context,
    pool: &PgPool,
    room: &serenity::all::GuildChannel,
    owner: UserId,
    imported: bool,
) -> Result<()> {
    ensure!(
        room.kind == ChannelType::Voice,
        "TempVoice controls require a voice channel"
    );
    let guild = room.guild_id.to_string();
    let channel = room.id.to_string();
    let bot_id = ctx.cache.current_user().id;
    let bot = room.guild_id.member(&ctx.http, bot_id).await?;
    let server = room.guild_id.to_partial_guild(&ctx.http).await?;
    ensure!(
        server
            .user_permissions_in(room, &bot)
            .contains(Permissions::VIEW_CHANNEL | Permissions::SEND_MESSAGES),
        "missing Discord permissions to publish TempVoice controls"
    );
    let reserved = sqlx::query(
        "UPDATE temp_voice_channels r SET settings = settings || jsonb_build_object('controls_pending', true)
         WHERE guild_id = $1 AND channel_id = $2 AND owner_user_id = $3
           AND NOT (settings ?| ARRAY['controls_message_id', 'controls_pending'])
           AND (NOT $4 OR EXISTS (SELECT 1 FROM temp_voice_creators c
              WHERE (c.guild_id, c.channel_id) = (r.guild_id, r.creator_channel_id)
                AND c.enabled AND c.legacy_id IS NOT NULL
                AND c.config->'restore_imported_controls' = 'true'::JSONB
                AND c.config->'interface_enabled' IS DISTINCT FROM 'false'::JSONB))",
    ).bind(&guild).bind(&channel).bind(owner.to_string()).bind(imported).execute(pool).await?.rows_affected();
    if reserved == 0 {
        return Ok(());
    }
    let receipt = tokio::time::timeout(
        std::time::Duration::from_secs(8),
        room.id.send_message(
            &ctx.http,
            CreateMessage::new()
                .content("Temporary voice room")
                .components(super::tempvoice_acl::controls())
                .nonce(Nonce::String(format!("tv-{channel}")))
                .enforce_nonce(true)
                .allowed_mentions(CreateAllowedMentions::new()),
        ),
    )
    .await??;
    ensure!(
        receipt.author.id == bot_id
            && receipt.channel_id == room.id
            && receipt.webhook_id.is_none(),
        "TempVoice controls receipt does not match the room"
    );
    sqlx::query(
        "UPDATE temp_voice_channels SET settings = (settings - 'controls_pending') ||
            jsonb_build_object('controls_message_id', $3::TEXT)
         WHERE guild_id = $1 AND channel_id = $2 AND settings->'controls_pending' = 'true'::JSONB",
    )
    .bind(&guild)
    .bind(&channel)
    .bind(receipt.id.to_string())
    .execute(pool)
    .await?;
    Ok(())
}

fn still_in_creator(
    ctx: &Context,
    guild_id: GuildId,
    user_id: UserId,
    creator: serenity::all::ChannelId,
) -> bool {
    ctx.cache.guild(guild_id).is_some_and(|guild| {
        guild
            .voice_states
            .get(&user_id)
            .and_then(|state| state.channel_id)
            == Some(creator)
    })
}

pub(super) fn handles_component(component: &ComponentInteraction) -> bool {
    let id = component.data.custom_id.as_str();
    matches!(id, SAVE | INFO) || super::tempvoice_acl::handles(id)
}

pub(super) async fn component(
    ctx: &Context,
    pool: &PgPool,
    interaction: &ComponentInteraction,
) -> Result<()> {
    let Some(guild) = interaction.guild_id else {
        return Ok(());
    };
    // The transfer picker itself can arrive as an ephemeral interaction response.
    let message = &interaction.message;
    let foreign_webhook = message.webhook_id.is_some_and(|webhook| {
        let own_application = message.application_id == Some(interaction.application_id)
            || webhook.get() == interaction.application_id.get();
        !own_application
            || !message
                .flags
                .is_some_and(|flags| flags.contains(MessageFlags::EPHEMERAL))
    });
    if message.author.id != ctx.cache.current_user().id
        || message.channel_id != interaction.channel_id
        || foreign_webhook
    {
        return Ok(());
    }
    if interaction.data.custom_id == super::tempvoice_acl::TRANSFER {
        return super::tempvoice_acl::transfer_picker(ctx, pool, guild, interaction).await;
    }
    if super::tempvoice_acl::handles(&interaction.data.custom_id) {
        interaction
            .create_response(
                &ctx.http,
                CreateInteractionResponse::Defer(
                    CreateInteractionResponseMessage::new().ephemeral(true),
                ),
            )
            .await?;
        let response = match super::tempvoice_acl::change(ctx, pool, guild, interaction).await {
            Ok(response) => response,
            Err(error) => {
                tracing::warn!(%error, "TempVoice access change or Discord reconciliation failed");
                "The operation could not be completed. Check the room configuration before trying again."
            }
        };
        interaction
            .edit_response(
                &ctx.http,
                EditInteractionResponse::new()
                    .content(response)
                    .allowed_mentions(CreateAllowedMentions::new()),
            )
            .await?;
        return Ok(());
    }
    let user = interaction.user.id.to_string();
    let channel = interaction.channel_id.to_string();
    let guild = guild.to_string();
    let result = sqlx::query_scalar::<_, String>(
        "SELECT owner_user_id FROM temp_voice_channels WHERE guild_id = $1 AND channel_id = $2",
    )
    .bind(&guild)
    .bind(&channel)
    .fetch_optional(pool)
    .await?;
    let response = match result.as_deref() {
        Some(owner) if owner == user && interaction.data.custom_id == SAVE => {
            let current = discord_channel(ctx, &guild, &channel).await?;
            ensure!(
                current.kind == ChannelType::Voice,
                "TempVoice room is not a voice channel"
            );
            let saved = sqlx::query(
                "INSERT INTO temp_voice_user_profiles (guild_id, user_id, preferences)
                 SELECT guild_id, owner_user_id, jsonb_build_object('creator_names',
                        jsonb_build_object(creator_channel_id, $4::TEXT))
                 FROM temp_voice_channels WHERE guild_id = $1 AND channel_id = $2 AND owner_user_id = $3
                 ON CONFLICT (guild_id, user_id) DO UPDATE SET
                    preferences = jsonb_set(temp_voice_user_profiles.preferences, '{creator_names}',
                        COALESCE(temp_voice_user_profiles.preferences->'creator_names', '{}'::JSONB)
                        || (EXCLUDED.preferences->'creator_names'), true),
                    updated_at = NOW()",
            )
            .bind(&guild)
            .bind(&channel)
            .bind(&user)
            .bind(&current.name)
            .execute(pool)
            .await?
            .rows_affected();
            if saved == 1 {
                "Saved your room name."
            } else {
                "This room has closed."
            }
        }
        Some(owner) if owner == user => {
            "You own this room. Use Discord channel settings to rename it."
        }
        _ => "Only the owner can use these controls in their temporary room.",
    };
    interaction
        .create_response(
            &ctx.http,
            CreateInteractionResponse::Message(
                CreateInteractionResponseMessage::new()
                    .content(response)
                    .ephemeral(true)
                    .allowed_mentions(CreateAllowedMentions::new()),
            ),
        )
        .await?;
    Ok(())
}

pub(super) async fn cleanup(ctx: &Context, pool: &PgPool, scope: Option<GuildId>) -> Result<()> {
    for guild in guilds(ctx, scope) {
        let guild_key = guild.to_string();
        let mut takeover = pool.begin().await?;
        if !super::noctis_recurring::native_gate(&mut takeover, "tempvoice_cleanup", &guild_key)
            .await?
        {
            continue;
        }
        let occupied = match ctx.cache.guild(guild) {
            Some(data) => data
                .voice_states
                .values()
                .filter_map(|state| state.channel_id)
                .map(|id| id.to_string())
                .collect::<Vec<_>>(),
            None => continue,
        };
        sqlx::query(
            "UPDATE temp_voice_channels r SET expires_at = CASE WHEN r.channel_id = ANY($2) THEN NULL
                ELSE NOW() + make_interval(secs => LEAST(86400, GREATEST(15,
                   COALESCE((to_jsonb(c)->>'delete_delay_seconds')::BIGINT, 600)))) END
             FROM temp_voice_creators c
             WHERE r.guild_id = $1 AND c.guild_id = r.guild_id AND c.channel_id = r.creator_channel_id
               AND ((r.channel_id = ANY($2)) = (r.expires_at IS NOT NULL))",
        )
        .bind(&guild_key)
        .bind(&occupied)
        .execute(pool)
        .await?;
        let expired: Vec<(String, String)> = sqlx::query_as(
            "SELECT channel_id, owner_user_id FROM temp_voice_channels
             WHERE guild_id = $1 AND expires_at <= NOW()
             ORDER BY expires_at LIMIT 25",
        )
        .bind(&guild_key)
        .fetch_all(pool)
        .await?;
        for (channel, owner) in expired {
            let lock = super::companion::get_user_lock(&guild_key, &owner);
            let _guard = lock.lock().await;
            if let Err(error) = remove_expired(ctx, pool, guild, &guild_key, &channel).await {
                tracing::warn!(%error, "TempVoice cleanup failed");
            }
        }
        takeover.commit().await?;
    }
    Ok(())
}

async fn remove_expired(
    ctx: &Context,
    pool: &PgPool,
    guild: GuildId,
    guild_key: &str,
    channel: &str,
) -> Result<()> {
    let id = serenity::all::ChannelId::new(snowflake(channel)?);
    let missing = match discord_channel(ctx, guild_key, channel).await {
        Ok(room) => {
            ensure!(
                room.kind == ChannelType::Voice,
                "TempVoice cleanup requires a voice channel"
            );
            let safe_to_remove = ctx.cache.guild(guild).is_some_and(|guild| {
                guild.channels.contains_key(&id)
                    && guild
                        .voice_states
                        .values()
                        .all(|voice| voice.channel_id != Some(id))
            });
            if !safe_to_remove {
                return Ok(());
            }
            room.id.delete(&ctx.http).await?;
            true
        }
        Err(error)
            if error
                .downcast_ref::<serenity::Error>()
                .is_some_and(is_unknown_channel) =>
        {
            true
        }
        Err(error) => return Err(error),
    };
    if missing {
        remove_record(pool, guild_key, channel).await?;
    }
    Ok(())
}

async fn remove_record(pool: &PgPool, guild_id: &str, channel_id: &str) -> Result<()> {
    sqlx::query("DELETE FROM temp_voice_channels WHERE guild_id = $1 AND channel_id = $2")
        .bind(guild_id)
        .bind(channel_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub(super) fn is_unknown_channel(error: &serenity::Error) -> bool {
    matches!(error, serenity::Error::Http(serenity::http::HttpError::UnsuccessfulRequest(response))
        if response.error.code == 10003)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "requires the isolated M-05 PostgreSQL fixture"]
    async fn database_creator_reads_only_profile_from_its_own_guild() {
        let pool = super::super::noctis_community::test_pool().await;
        sqlx::query(
            "INSERT INTO temp_voice_creators (guild_id, channel_id, config)
             VALUES ('5105', '12', '{\"default_name\":\"Voice {user}\"}'), ('5106', '12', '{}')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO temp_voice_user_profiles (guild_id, user_id, name, status)
             VALUES ('5105', '10', 'First fixture room', 'Ready'),
                    ('5106', '10', 'Second fixture room', 'Away')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let creator = load_creator(&pool, "5105", "12", "10")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(creator.default_name.as_deref(), Some("First fixture room"));
        assert_eq!(creator.default_status.as_deref(), Some("Ready"));
        let creator = load_creator(&pool, "5106", "12", "10")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(creator.default_name.as_deref(), Some("Second fixture room"));
        assert!(
            load_creator(&pool, "5107", "12", "10")
                .await
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn restores_saved_name_and_bounds_template() {
        assert_eq!(
            room_name(Some("Saved room"), Some("Voice {user}"), "Ada"),
            "Saved room"
        );
        assert_eq!(
            room_name(Some(" "), Some("Voice {user}"), "Ada"),
            "Voice Ada"
        );
        assert_eq!(room_name(Some(&"a".repeat(150)), None, "").len(), 100);
    }

    #[test]
    fn owner_overwrites_never_delegate_server_wide_privileges() {
        assert!(!owner_permissions(false).contains(Permissions::MANAGE_CHANNELS));
        assert!(owner_permissions(true).contains(Permissions::MANAGE_CHANNELS));
        assert!(
            !owner_permissions(true)
                .intersects(Permissions::ADMINISTRATOR | Permissions::MANAGE_ROLES)
        );
    }
}
