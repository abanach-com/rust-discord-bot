use anyhow::{Context as _, Result, ensure};
use serenity::all::{
    ChannelType, ComponentInteraction, Context, CreateActionRow, CreateAllowedMentions,
    CreateInteractionResponse, CreateInteractionResponseMessage, CreateSelectMenu,
    CreateSelectMenuKind, EditChannel, GuildChannel, GuildId, PermissionOverwrite,
    PermissionOverwriteType, Permissions, UserId,
};
use sqlx::{PgPool, Postgres, Transaction};

use super::{
    ROOM_QUERY, Room, apply, discord_channel, is_in, overwrite_key, permission_state, permitted,
    queue, selector, snowflake,
};

pub(in crate::discord) const TRANSFER: &str = "noctis:tempvoice:transfer";
const PICK: &str = "noctis:tempvoice:transfer-to:";

pub(super) fn handles(id: &str) -> bool {
    id.starts_with(PICK)
}

pub(in crate::discord) async fn transfer_picker(
    ctx: &Context,
    pool: &PgPool,
    guild: GuildId,
    interaction: &ComponentInteraction,
) -> Result<()> {
    let mut reply = CreateInteractionResponseMessage::new()
        .ephemeral(true)
        .allowed_mentions(CreateAllowedMentions::new());
    let owner = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        picker_owner(ctx, pool, guild, interaction),
    )
    .await??;
    if let Some(owner) = owner {
        reply = reply
            .content("Choose a member currently in this room.")
            .components(vec![CreateActionRow::SelectMenu(
                CreateSelectMenu::new(
                    format!("{PICK}{owner}"),
                    CreateSelectMenuKind::User {
                        default_users: None,
                    },
                )
                .min_values(1)
                .max_values(1),
            )]);
    } else {
        reply =
            reply.content("Join a tracked temporary voice room where you can transfer ownership.");
    }
    interaction
        .create_response(&ctx.http, CreateInteractionResponse::Message(reply))
        .await?;
    Ok(())
}

async fn picker_owner(
    ctx: &Context,
    pool: &PgPool,
    guild: GuildId,
    interaction: &ComponentInteraction,
) -> Result<Option<String>> {
    let actor = match interaction.member.as_ref() {
        Some(actor) if actor.user.id == interaction.user.id && !actor.user.bot => actor,
        _ => return Ok(None),
    };
    if !is_in(ctx, guild, actor.user.id, interaction.channel_id) {
        return Ok(None);
    }
    let guild_id = guild.to_string();
    let channel = interaction.channel_id.to_string();
    let mut tx = pool.begin().await?;
    let room: Option<Room> = sqlx::query_as(ROOM_QUERY)
        .bind(&guild_id)
        .bind(&channel)
        .fetch_optional(&mut *tx)
        .await?;
    let Some(room) = room else { return Ok(None) };
    Ok(
        permitted(&mut tx, &guild_id, &channel, &room, actor, "transfer")
            .await?
            .then_some(room.owner),
    )
}

pub(super) async fn change(
    ctx: &Context,
    pool: &PgPool,
    guild_id: GuildId,
    interaction: &ComponentInteraction,
) -> Result<&'static str> {
    let guild = guild_id.to_string();
    let channel_id = interaction.channel_id;
    let channel = channel_id.to_string();
    let expected = interaction
        .data
        .custom_id
        .strip_prefix(PICK)
        .context("invalid transfer control")?;
    let target_id = selector(interaction)?;
    let target = target_id.to_string();
    let actor_id = interaction.user.id;
    if target == expected
        || !is_in(ctx, guild_id, actor_id, channel_id)
        || !is_in(ctx, guild_id, target_id, channel_id)
    {
        return Ok("Choose another human who is currently in this room.");
    }

    let actor = guild_id.member(&ctx.http, actor_id).await?;
    let member = guild_id.member(&ctx.http, target_id).await?;
    ensure!(
        actor.user.id == actor_id
            && member.user.id == target_id
            && !actor.user.bot
            && !member.user.bot,
        "TempVoice ownership requires a human"
    );
    let voice = discord_channel(ctx, &guild, &channel).await?;
    ensure!(
        voice.kind == ChannelType::Voice,
        "TempVoice ownership requires a voice channel"
    );
    let mut tx = pool.begin().await?;
    let owner: Option<String> = sqlx::query_scalar(
        "SELECT owner_user_id FROM temp_voice_channels WHERE guild_id = $1 AND channel_id = $2 FOR UPDATE",
    ).bind(&guild).bind(&channel).fetch_optional(&mut *tx).await?;
    if owner.as_deref() != Some(expected) {
        return Ok("The room owner changed. Open the transfer control again.");
    }
    let room: Room = sqlx::query_as(ROOM_QUERY)
        .bind(&guild)
        .bind(&channel)
        .fetch_one(&mut *tx)
        .await?;
    if !permitted(&mut tx, &guild, &channel, &room, &actor, "transfer").await? {
        return Ok("You do not have permission to transfer this room.");
    }
    if permission_state(&mut *tx, &guild, &channel, &target)
        .await?
        .as_deref()
        == Some("blocked")
    {
        return Ok("Clear that member's block before transferring ownership.");
    }
    let creator = super::super::tempvoice::load_creator(&mut *tx, &guild, &room.creator, &target)
        .await?
        .context("TempVoice creator is disabled")?;
    let room_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM temp_voice_channels WHERE guild_id = $1")
            .bind(&guild)
            .fetch_one(&mut *tx)
            .await?;
    let identity = Identity::new(&creator, member.display_name(), room_count);
    let companion: Option<String> = sqlx::query_scalar(
        "SELECT text_channel_id FROM temp_voice_text_chats WHERE guild_id = $1 AND voice_channel_id = $2",
    ).bind(&guild).bind(&channel).fetch_optional(&mut *tx).await?;
    tokio::time::timeout(
        std::time::Duration::from_secs(8),
        destinations(ctx, &voice, companion.as_deref()),
    )
    .await??;
    // Recheck the live channel after the network and row-lock awaits.
    if !is_in(ctx, guild_id, actor_id, channel_id) || !is_in(ctx, guild_id, target_id, channel_id) {
        return Ok("One of the members left the room. Open the transfer control again.");
    }
    if !stage(
        &mut tx,
        &guild,
        &channel,
        expected,
        &target,
        &actor_id.to_string(),
        &identity,
    )
    .await?
    {
        return Ok("Another transfer is still being reconciled.");
    }
    tx.commit().await?;
    if let Err(error) = apply(ctx, pool, &guild, &channel).await {
        tracing::warn!(%error, "TempVoice ownership saved and queued for Discord reconciliation");
        return Ok("Ownership was saved. Discord permissions and room identity are pending.");
    }
    Ok("The room now belongs to the selected member.")
}

struct Identity {
    name: String,
    status: Option<String>,
}

impl Identity {
    fn new(
        creator: &super::super::tempvoice::Creator,
        display_name: &str,
        room_count: i64,
    ) -> Self {
        let template = creator.config["default_name"].as_str().map(|name| {
            name.replace("{count}", &room_count.to_string())
                .replace("{region}", "")
        });
        let name = super::super::tempvoice::room_name(
            creator.default_name.as_deref(),
            template.as_deref(),
            display_name,
        );
        Self {
            name: if name.is_empty() {
                "Temporary room".into()
            } else {
                name
            },
            status: creator
                .default_status
                .as_ref()
                .map(|value| {
                    value
                        .chars()
                        .filter(|ch| !ch.is_control())
                        .take(500)
                        .collect::<String>()
                        .trim()
                        .to_owned()
                })
                .filter(|value| !value.is_empty()),
        }
    }
}

async fn stage(
    tx: &mut Transaction<'_, Postgres>,
    guild: &str,
    channel: &str,
    previous: &str,
    target: &str,
    actor: &str,
    identity: &Identity,
) -> Result<bool> {
    let event: Option<i64> = sqlx::query_scalar(
        "WITH changed AS (
           UPDATE temp_voice_channels SET owner_user_id = $4, name = $6, status = $7,
              settings = settings || jsonb_build_object('owner_transfer_event', -nextval('noctis_community_runtime_id'))
           WHERE guild_id = $1 AND channel_id = $2 AND owner_user_id = $3 AND owner_user_id <> $4
               AND NOT (settings ? 'owner_transfer_event')
           RETURNING (settings->>'owner_transfer_event')::BIGINT AS event_id
         )
         INSERT INTO temp_voice_events (guild_id, legacy_id, channel_id, actor_user_id, target_user_id, event_kind)
         SELECT $1, event_id, $2, $5, $3, 'ownership_transfer' FROM changed RETURNING legacy_id",
    ).bind(guild).bind(channel).bind(previous).bind(target).bind(actor)
        .bind(&identity.name).bind(&identity.status).fetch_optional(&mut **tx).await?;
    if event.is_some() {
        queue(tx, guild, channel).await?;
    }
    Ok(event.is_some())
}

#[derive(sqlx::FromRow)]
struct Pending {
    former_owner_id: Option<String>,
    owner_id: String,
    name: String,
    status: Option<String>,
    text_channel_id: Option<String>,
}

pub(super) struct Transfer {
    pub former_owner: UserId,
    owner: UserId,
    name: String,
    status: Option<String>,
    text_channel_id: Option<String>,
}

pub(super) async fn pending(
    tx: &mut Transaction<'_, Postgres>,
    guild: &str,
    channel: &str,
) -> Result<Option<Transfer>> {
    let row: Option<Pending> = sqlx::query_as(
        "SELECT e.target_user_id AS former_owner_id, r.owner_user_id AS owner_id, r.name, r.status, t.text_channel_id
         FROM temp_voice_channels r
         LEFT JOIN temp_voice_events e ON (e.guild_id, e.channel_id) = (r.guild_id, r.channel_id)
           AND e.legacy_id = (r.settings->>'owner_transfer_event')::BIGINT AND e.event_kind = 'ownership_transfer'
         LEFT JOIN temp_voice_text_chats t ON (t.guild_id, t.voice_channel_id) = (r.guild_id, r.channel_id)
         WHERE r.guild_id = $1 AND r.channel_id = $2 AND r.settings ? 'owner_transfer_event'",
    ).bind(guild).bind(channel).fetch_optional(&mut **tx).await?;
    row.map(|row| {
        Ok(Transfer {
            former_owner: UserId::new(snowflake(
                row.former_owner_id
                    .as_deref()
                    .context("former TempVoice owner requires manual reconciliation")?,
            )?),
            owner: UserId::new(snowflake(&row.owner_id)?),
            name: row.name,
            status: row.status,
            text_channel_id: row.text_channel_id,
        })
    })
    .transpose()
}

impl Transfer {
    pub(super) async fn apply(
        &self,
        ctx: &Context,
        voice: &GuildChannel,
        expected: Vec<PermissionOverwrite>,
        users: &[(UserId, String)],
    ) -> Result<()> {
        let text = destinations(ctx, voice, self.text_channel_id.as_deref()).await?;
        let mut current = voice.permission_overwrites.clone();
        current.sort_unstable_by_key(overwrite_key);
        if current != expected || voice.name != self.name {
            voice
                .id
                .edit(
                    &ctx.http,
                    EditChannel::new()
                        .name(&self.name)
                        .permissions(expected)
                        .audit_log_reason("Transfer temporary voice ownership"),
                )
                .await?;
        }
        if let Some(text) = text {
            let expected = companion_overwrites(
                &text.permission_overwrites,
                self.former_owner,
                self.owner,
                users,
            );
            if expected != text.permission_overwrites {
                text.id
                    .edit(
                        &ctx.http,
                        EditChannel::new()
                            .permissions(expected)
                            .audit_log_reason("Transfer temporary voice ownership"),
                    )
                    .await?;
            }
        }
        ctx.http
            .edit_voice_status(
                voice.id,
                &serde_json::json!({"status": self.status}),
                Some("Transfer temporary voice ownership"),
            )
            .await?;
        Ok(())
    }
}

async fn destinations(
    ctx: &Context,
    voice: &GuildChannel,
    companion: Option<&str>,
) -> Result<Option<GuildChannel>> {
    let bot_id = ctx.cache.current_user().id;
    let bot = voice.guild_id.member(&ctx.http, bot_id).await?;
    let guild = voice.guild_id.to_partial_guild(&ctx.http).await?;
    let voice_permissions = Permissions::VIEW_CHANNEL
        | Permissions::MANAGE_CHANNELS
        | Permissions::MANAGE_ROLES
        | Permissions::SET_VOICE_CHANNEL_STATUS;
    ensure!(
        guild
            .user_permissions_in(voice, &bot)
            .contains(voice_permissions),
        "missing Discord permissions to reconcile TempVoice ownership"
    );
    let text = if let Some(id) = companion {
        let text = discord_channel(ctx, &voice.guild_id.to_string(), id).await?;
        ensure!(
            text.kind == ChannelType::Text
                && guild
                    .user_permissions_in(&text, &bot)
                    .contains(Permissions::VIEW_CHANNEL | Permissions::MANAGE_ROLES),
            "TempVoice companion channel cannot be updated"
        );
        Some(text)
    } else {
        None
    };
    Ok(text)
}

fn companion_overwrites(
    overwrites: &[PermissionOverwrite],
    former: UserId,
    owner: UserId,
    users: &[(UserId, String)],
) -> Vec<PermissionOverwrite> {
    let former_kind = PermissionOverwriteType::Member(former);
    let owner_kind = PermissionOverwriteType::Member(owner);
    let mask =
        Permissions::VIEW_CHANNEL | Permissions::SEND_MESSAGES | Permissions::READ_MESSAGE_HISTORY;
    let explicit = users
        .iter()
        .find(|(user, _)| *user == former)
        .map(|(_, state)| state.as_str());
    let mut result = overwrites.to_vec();
    if let Some(entry) = result.iter_mut().find(|entry| entry.kind == former_kind) {
        entry.allow.remove(mask);
        entry.deny.remove(mask);
    }
    for (kind, state) in [
        (former_kind, explicit.unwrap_or("")),
        (owner_kind, "trusted"),
    ] {
        if !matches!(state, "trusted" | "invited" | "blocked") {
            continue;
        }
        let entry = if let Some(index) = result.iter().position(|entry| entry.kind == kind) {
            &mut result[index]
        } else {
            result.push(PermissionOverwrite {
                kind,
                allow: Permissions::empty(),
                deny: Permissions::empty(),
            });
            result.last_mut().expect("overwrite just inserted")
        };
        if state == "blocked" {
            entry.allow.remove(mask);
            entry.deny |= mask;
        } else {
            entry.deny.remove(mask);
            entry.allow |= mask;
        }
    }
    result.retain(|entry| !(entry.allow | entry.deny).is_empty());
    result
}

#[cfg(test)]
mod tests;
