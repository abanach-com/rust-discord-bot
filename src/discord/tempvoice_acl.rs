mod transfer;

pub(super) use transfer::{TRANSFER, transfer_picker};

use std::{collections::BTreeMap, time::Duration};

use anyhow::{Result, ensure};
use serde::Deserialize;
use serenity::all::{
    ChannelId, ChannelType, ComponentInteraction, ComponentInteractionDataKind, Context,
    CreateActionRow, CreateButton, CreateSelectMenu, CreateSelectMenuKind, EditChannel, EditMember,
    GuildChannel, GuildId, PermissionOverwrite, PermissionOverwriteType, Permissions, RoleId,
    UserId,
};
use sqlx::{PgPool, Postgres, Transaction};

use super::noctis_community::{discord_channel, snowflake};

const ACCESS: &str = "noctis:tempvoice:access";
const WAITING: &str = "noctis:tempvoice:waiting";
const ADMIT: &str = "noctis:tempvoice:admit";
const TRUST: &str = "noctis:tempvoice:trust";
const BLOCK: &str = "noctis:tempvoice:block";
const CLEAR: &str = "noctis:tempvoice:clear";

pub(super) fn handles(id: &str) -> bool {
    matches!(
        id,
        ACCESS | WAITING | ADMIT | TRUST | BLOCK | CLEAR | TRANSFER
    ) || transfer::handles(id)
}

pub(super) fn controls() -> Vec<CreateActionRow> {
    let select = |id, label| {
        CreateActionRow::SelectMenu(
            CreateSelectMenu::new(
                id,
                CreateSelectMenuKind::User {
                    default_users: None,
                },
            )
            .placeholder(label)
            .min_values(1)
            .max_values(1),
        )
    };
    vec![
        CreateActionRow::Buttons(vec![
            CreateButton::new(ACCESS).label("Change access"),
            CreateButton::new(WAITING).label("Toggle waiting room"),
            CreateButton::new(super::tempvoice::SAVE).label("Save room name"),
            CreateButton::new(super::tempvoice::INFO).label("Room info"),
            CreateButton::new(TRANSFER).label("Transfer ownership"),
        ]),
        select(ADMIT, "Admit a waiting member"),
        select(TRUST, "Trust a member"),
        select(BLOCK, "Block a member"),
        select(CLEAR, "Clear a member override"),
    ]
}

#[derive(sqlx::FromRow)]
struct Room {
    owner: String,
    creator: String,
    category: Option<String>,
    mode: String,
    waiting: bool,
    waiting_channel: Option<String>,
    native_admin: bool,
    owner_can_transfer: Option<bool>,
}

const ROOM_QUERY: &str =
    "SELECT r.owner_user_id AS owner, r.creator_channel_id AS creator, c.category_id AS category,
       COALESCE(r.settings->>'privacy_mode', to_jsonb(r)->>'privacy_mode', 'public') AS mode,
       COALESCE((r.settings->>'waiting_room')::BOOLEAN, (to_jsonb(r)->>'waiting_room')::BOOLEAN, false) AS waiting,
       COALESCE(m.config->>'waiting_room_channel_id', c.config->>'waiting_room_channel_id') AS waiting_channel,
       COALESCE((c.config->>'owner_native_admin')::BOOLEAN, false) AS native_admin,
       COALESCE((m.config->>'owner_can_transfer')::BOOLEAN, (c.config->>'owner_can_transfer')::BOOLEAN) AS owner_can_transfer
     FROM temp_voice_channels r JOIN temp_voice_creators c
       ON r.guild_id = c.guild_id AND r.creator_channel_id = c.channel_id
     LEFT JOIN guild_module_settings m ON m.guild_id = r.guild_id AND m.module_id = 'tempvoice' AND m.enabled
     WHERE r.guild_id = $1 AND r.channel_id = $2";

#[derive(Deserialize)]
struct Rule {
    #[serde(default)]
    owner: bool,
    #[serde(default)]
    trusted: bool,
    #[serde(default)]
    everyone: bool,
    #[serde(default)]
    manager: bool,
    #[serde(default)]
    moderator: bool,
}

fn policy_allows(
    rule: &Rule,
    overrides: (Option<bool>, Option<bool>),
    owner: bool,
    trusted: bool,
    scopes: &[String],
) -> bool {
    if let Some(allowed) = overrides.0.or(overrides.1) {
        return allowed;
    }
    let manager = scopes.iter().any(|scope| scope == "manager");
    let moderator = scopes.iter().any(|scope| scope == "moderator");
    rule.everyone
        || rule.owner && owner
        || rule.trusted && trusted
        || rule.manager && manager
        || rule.moderator && (manager || moderator)
}

async fn permitted(
    tx: &mut Transaction<'_, Postgres>,
    guild: &str,
    room_id: &str,
    room: &Room,
    actor: &serenity::all::Member,
    action: &str,
) -> Result<bool> {
    let actor_id = actor.user.id.to_string();
    let roles = actor
        .roles
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    let rule: Option<serde_json::Value> = sqlx::query_scalar(
        "SELECT policy FROM temp_voice_action_policies WHERE guild_id = $1 AND action = $2",
    )
    .bind(guild)
    .bind(action)
    .fetch_optional(&mut **tx)
    .await?;
    let mut rule: Rule = if let Some(rule) = rule {
        serde_json::from_value(rule)?
    } else {
        Rule {
            owner: true,
            trusted: false,
            everyone: false,
            manager: true,
            moderator: matches!(action, "block" | "unblock"),
        }
    };
    if action == "transfer"
        && let Some(enabled) = room.owner_can_transfer
    {
        rule.owner &= enabled;
    }
    let overrides: (Option<bool>, Option<bool>) = sqlx::query_as(
        "SELECT bool_and(COALESCE((policy->>'allow')::BOOLEAN, false)) FILTER (WHERE subject_kind = 'user'),
                bool_and(COALESCE((policy->>'allow')::BOOLEAN, false)) FILTER (WHERE subject_kind = 'role')
         FROM temp_voice_action_overrides WHERE guild_id = $1 AND action = $2 AND
            ((subject_kind = 'user' AND subject_id = $3) OR (subject_kind = 'role' AND subject_id = ANY($4)))",
    ).bind(guild).bind(action).bind(&actor_id).bind(&roles).fetch_one(&mut **tx).await?;
    let scopes: Vec<String> = sqlx::query_scalar(
        "SELECT COALESCE(to_jsonb(r)->>'scope', m.config->'staff_role_scopes'->>r.role_id, 'support')
         FROM temp_voice_staff_roles r LEFT JOIN guild_module_settings m
           ON m.guild_id = r.guild_id AND m.module_id = 'tempvoice' AND m.enabled
         WHERE r.guild_id = $1 AND r.role_id = ANY($2)",
    )
    .bind(guild)
    .bind(&roles)
    .fetch_all(&mut **tx)
    .await?;
    let trusted = permission_state(&mut **tx, guild, room_id, &actor_id)
        .await?
        .as_deref()
        == Some("trusted");
    Ok(policy_allows(
        &rule,
        overrides,
        room.owner == actor_id,
        trusted,
        &scopes,
    ))
}

async fn permission_state<'a>(
    executor: impl sqlx::PgExecutor<'a>,
    guild: &str,
    channel: &str,
    user: &str,
) -> Result<Option<String>> {
    Ok(sqlx::query_scalar::<_, Option<String>>(
        "SELECT COALESCE(permissions->>'permission_state', to_jsonb(p)->>'permission_state')
         FROM temp_voice_permissions p WHERE guild_id = $1 AND channel_id = $2 AND user_id = $3",
    )
    .bind(guild)
    .bind(channel)
    .bind(user)
    .fetch_optional(executor)
    .await?
    .flatten())
}

async fn waiting_channel<'a>(
    ctx: &Context,
    executor: impl sqlx::PgExecutor<'a>,
    guild: &str,
    room_id: &str,
    room: &Room,
) -> Result<ChannelId> {
    let id = room
        .waiting_channel
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("Configure a waiting channel first"))?;
    ensure!(
        id != room_id && id != room.creator,
        "waiting channel must be distinct from the room and creator"
    );
    let occupied: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM temp_voice_creators WHERE guild_id = $1 AND channel_id = $2
                       UNION ALL
                       SELECT 1 FROM temp_voice_channels WHERE guild_id = $1 AND channel_id = $2)",
    )
    .bind(guild)
    .bind(id)
    .fetch_one(executor)
    .await?;
    ensure!(
        !occupied,
        "waiting channel cannot be a TempVoice creator or room"
    );
    let channel = discord_channel(ctx, guild, id).await?;
    ensure!(
        channel.kind == ChannelType::Voice,
        "waiting channel must be a voice channel"
    );
    let managed: bool = ctx
        .cache
        .guild(channel.guild_id)
        .is_some_and(|guild| guild.channels.contains_key(&channel.id));
    ensure!(
        managed,
        "waiting channel is not available in the voice cache"
    );
    Ok(channel.id)
}

pub(super) fn is_in(ctx: &Context, guild: GuildId, user: UserId, channel: ChannelId) -> bool {
    ctx.cache.unavailable_guilds().get(&guild).is_none()
        && ctx.cache.guild(guild).is_some_and(|guild| {
            guild
                .voice_states
                .get(&user)
                .and_then(|state| state.channel_id)
                == Some(channel)
        })
}

pub(super) async fn redirect_uninvited(
    ctx: &Context,
    pool: &PgPool,
    guild_id: GuildId,
    channel: ChannelId,
    user_id: UserId,
) -> Result<bool> {
    let guild = guild_id.to_string();
    let channel_id = channel.to_string();
    let user = user_id.to_string();
    let Some(room): Option<Room> = sqlx::query_as(ROOM_QUERY)
        .bind(&guild)
        .bind(&channel_id)
        .fetch_optional(pool)
        .await?
    else {
        return Ok(false);
    };
    if room.waiting
        && room.owner != user
        && !matches!(
            permission_state(pool, &guild, &channel_id, &user)
                .await?
                .as_deref(),
            Some("trusted" | "invited")
        )
    {
        let waiting = waiting_channel(ctx, pool, &guild, &channel_id, &room).await?;
        let member = guild_id.member(&ctx.http, user_id).await?;
        let ordinary_member = ctx.cache.guild(guild_id).is_some_and(|guild| {
            guild.owner_id != user_id
                && !member.roles.iter().any(|id| {
                    guild
                        .roles
                        .get(id)
                        .is_some_and(|role| role.permissions.contains(Permissions::ADMINISTRATOR))
                })
        });
        if !member.user.bot && ordinary_member && is_in(ctx, guild_id, user_id, channel) {
            guild_id
                .edit_member(&ctx.http, user_id, EditMember::new().voice_channel(waiting))
                .await?;
        }
    }
    Ok(true)
}

fn selector(interaction: &ComponentInteraction) -> Result<UserId> {
    if let ComponentInteractionDataKind::UserSelect { values } = &interaction.data.kind
        && let [user] = values.as_slice()
    {
        return Ok(*user);
    }
    anyhow::bail!("choose one user")
}

pub(super) async fn change(
    ctx: &Context,
    pool: &PgPool,
    guild_id: GuildId,
    interaction: &ComponentInteraction,
) -> Result<&'static str> {
    if transfer::handles(&interaction.data.custom_id) {
        return transfer::change(ctx, pool, guild_id, interaction).await;
    }
    let guild = guild_id.to_string();
    let channel = interaction.channel_id.to_string();
    let id = interaction.data.custom_id.as_str();
    let policy = match id {
        ACCESS => "access",
        WAITING => "waiting",
        ADMIT => "invite",
        TRUST => "trust",
        BLOCK => "block",
        CLEAR => "unblock",
        _ => anyhow::bail!("unknown TempVoice control"),
    };
    let actor = guild_id.member(&ctx.http, interaction.user.id).await?;
    let mut tx = pool.begin().await?;
    let owner: Option<String> = sqlx::query_scalar(
        "SELECT owner_user_id FROM temp_voice_channels WHERE guild_id = $1 AND channel_id = $2 FOR UPDATE",
    ).bind(&guild).bind(&channel).fetch_optional(&mut *tx).await?;
    if owner.is_none() {
        return Ok("This room is no longer active.");
    }
    let room: Room = sqlx::query_as(ROOM_QUERY)
        .bind(&guild)
        .bind(&channel)
        .fetch_one(&mut *tx)
        .await?;
    if !permitted(&mut tx, &guild, &channel, &room, &actor, policy).await? {
        return Ok("You do not have permission to change this room.");
    }

    let mut admission = None;
    if id == ACCESS || id == WAITING {
        let (mode, wait) = if id == ACCESS {
            let mode = match room.mode.as_str() {
                "public" => "locked",
                "locked" => "hidden",
                _ => "public",
            };
            (mode, room.waiting)
        } else {
            if !room.waiting {
                waiting_channel(ctx, &mut *tx, &guild, &channel, &room).await?;
            }
            (room.mode.as_str(), !room.waiting)
        };
        sqlx::query(
            "UPDATE temp_voice_channels SET settings = settings ||
                jsonb_build_object('privacy_mode', $3::TEXT, 'waiting_room', $4::BOOLEAN)
             WHERE guild_id = $1 AND channel_id = $2",
        )
        .bind(&guild)
        .bind(&channel)
        .bind(mode)
        .bind(wait)
        .execute(&mut *tx)
        .await?;
    } else {
        let user = selector(interaction)?;
        let key = user.to_string();
        ensure!(
            key != room.owner && !guild_id.member(&ctx.http, user).await?.user.bot,
            "choose a non-owner human on this server"
        );
        if id == CLEAR {
            sqlx::query("DELETE FROM temp_voice_permissions WHERE guild_id = $1 AND channel_id = $2 AND user_id = $3")
                .bind(&guild).bind(&channel).bind(&key).execute(&mut *tx).await?;
        } else {
            let state = match id {
                TRUST => "trusted",
                BLOCK => "blocked",
                _ => {
                    ensure!(room.waiting, "waiting room is disabled");
                    let waiting = waiting_channel(ctx, &mut *tx, &guild, &channel, &room).await?;
                    if !is_in(ctx, guild_id, user, waiting) {
                        return Ok("That member is no longer waiting.");
                    }
                    if permission_state(&mut *tx, &guild, &channel, &key)
                        .await?
                        .as_deref()
                        == Some("blocked")
                    {
                        return Ok("Clear the block before admitting that member.");
                    }
                    admission = Some((user, waiting));
                    "invited"
                }
            };
            sqlx::query(
                "INSERT INTO temp_voice_permissions (guild_id, channel_id, user_id, permissions)
                 VALUES ($1, $2, $3, jsonb_build_object('permission_state', $4::TEXT))
                 ON CONFLICT (guild_id, channel_id, user_id) DO UPDATE SET
                    permissions = temp_voice_permissions.permissions || EXCLUDED.permissions, updated_at = NOW()",
            ).bind(&guild).bind(&channel).bind(&key).bind(state).execute(&mut *tx).await?;
        }
    }
    queue(&mut tx, &guild, &channel).await?;
    tx.commit().await?;
    if let Err(error) = apply(ctx, pool, &guild, &channel).await {
        tracing::warn!(%error, "TempVoice access saved and queued for retry");
        return Ok("Access settings were saved. Discord permissions will retry.");
    }
    if let Some((user, waiting)) = admission {
        if !is_in(ctx, guild_id, user, waiting) {
            return Ok("Access granted. The member left the waiting room.");
        }
        guild_id
            .edit_member(
                &ctx.http,
                user,
                EditMember::new().voice_channel(interaction.channel_id),
            )
            .await?;
    }
    Ok("TempVoice access saved.")
}

pub(super) async fn queue(
    tx: &mut Transaction<'_, Postgres>,
    guild: &str,
    channel: &str,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO temp_voice_acl_reconciliation (guild_id, channel_id, next_attempt_at, attempts)
         VALUES ($1, $2, NOW(), 0) ON CONFLICT (guild_id, channel_id)
         DO UPDATE SET next_attempt_at = NOW(), attempts = 0",
    ).bind(guild).bind(channel).execute(&mut **tx).await?;
    Ok(())
}

pub(super) async fn tick(ctx: &Context, pool: &PgPool, scope: Option<GuildId>) -> Result<()> {
    let jobs: Vec<(String, String)> = sqlx::query_as(
        "SELECT guild_id, channel_id FROM temp_voice_acl_reconciliation
         WHERE next_attempt_at <= NOW() AND guild_id = ANY($1)
         ORDER BY next_attempt_at LIMIT 25",
    )
    .bind(
        super::noctis_community::guilds(ctx, scope)
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
    )
    .fetch_all(pool)
    .await?;
    for (guild, channel) in jobs {
        if let Err(error) = apply(ctx, pool, &guild, &channel).await {
            tracing::warn!(%error, "TempVoice ACL reconciliation failed");
            sqlx::query(
                "UPDATE temp_voice_acl_reconciliation
                 SET attempts = LEAST(attempts, 29) + 1,
                     next_attempt_at = NOW() + make_interval(secs => LEAST(1800, 15 * (1 << LEAST(attempts, 7))))
                 WHERE guild_id = $1 AND channel_id = $2 AND next_attempt_at <= NOW()",
            ).bind(guild).bind(channel).execute(pool).await?;
        }
    }
    Ok(())
}

fn overwrite_key(overwrite: &PermissionOverwrite) -> (bool, u64) {
    match overwrite.kind {
        PermissionOverwriteType::Member(user) => (true, user.get()),
        PermissionOverwriteType::Role(role) => (false, role.get()),
        _ => unreachable!("unsupported Discord overwrite kind"),
    }
}

fn desired_overwrites(
    room: &GuildChannel,
    baseline: &GuildChannel,
    acl: &Room,
    users: &[(UserId, String)],
    bot: UserId,
    former_owner: Option<UserId>,
) -> Result<Vec<PermissionOverwrite>> {
    let connect = Permissions::CONNECT;
    let view = Permissions::VIEW_CHANNEL;
    let mask = connect | view;
    let everyone = (false, room.guild_id.get());
    let owner = (true, snowflake(&acl.owner)?);
    let mut entries = BTreeMap::new();
    for overwrite in &room.permission_overwrites {
        let mut clean = overwrite.clone();
        clean.allow.remove(mask);
        clean.deny.remove(mask);
        if former_owner.is_some_and(|user| clean.kind == PermissionOverwriteType::Member(user)) {
            clean
                .allow
                .remove(super::tempvoice::owner_permissions(true));
        }
        entries.insert(overwrite_key(overwrite), clean);
    }
    for overwrite in &baseline.permission_overwrites {
        let entry = entries
            .entry(overwrite_key(overwrite))
            .or_insert(PermissionOverwrite {
                kind: overwrite.kind,
                allow: Permissions::empty(),
                deny: Permissions::empty(),
            });
        entry.allow |= overwrite.allow & mask;
        entry.deny |= overwrite.deny & mask;
    }
    let restricted = match (acl.mode.as_str(), acl.waiting) {
        ("hidden", _) => mask,
        ("locked", _) | (_, true) => connect,
        _ => Permissions::empty(),
    };
    for entry in entries.values_mut() {
        entry.allow.remove(restricted);
    }
    let base = entries.entry(everyone).or_insert(PermissionOverwrite {
        kind: PermissionOverwriteType::Role(RoleId::new(everyone.1)),
        allow: Permissions::empty(),
        deny: Permissions::empty(),
    });
    base.deny |= restricted;
    for (user, state) in users {
        if user.get() == owner.1 {
            continue;
        }
        let entry = entries
            .entry((true, user.get()))
            .or_insert(PermissionOverwrite {
                kind: PermissionOverwriteType::Member(*user),
                allow: Permissions::empty(),
                deny: Permissions::empty(),
            });
        if state == "blocked" {
            entry.allow.remove(mask);
            entry.deny |= mask;
        } else if matches!(state.as_str(), "trusted" | "invited") {
            entry.deny.remove(mask);
            entry.allow |= mask;
        }
    }
    let owner = entries.entry(owner).or_insert(PermissionOverwrite {
        kind: PermissionOverwriteType::Member(UserId::new(owner.1)),
        allow: Permissions::empty(),
        deny: Permissions::empty(),
    });
    owner.allow |= super::tempvoice::owner_permissions(acl.native_admin);
    owner.deny.remove(owner.allow);
    let assistant = entries
        .entry((true, bot.get()))
        .or_insert(PermissionOverwrite {
            kind: PermissionOverwriteType::Member(bot),
            allow: Permissions::empty(),
            deny: Permissions::empty(),
        });
    let bot_access =
        view | connect | Permissions::SEND_MESSAGES | Permissions::READ_MESSAGE_HISTORY;
    assistant.deny.remove(bot_access);
    assistant.allow |= bot_access;
    Ok(entries
        .into_values()
        .filter(|entry| !(entry.allow | entry.deny).is_empty())
        .collect())
}

async fn apply(ctx: &Context, pool: &PgPool, guild: &str, channel: &str) -> Result<()> {
    let mut tx = pool.begin().await?;
    // Lock the room first, matching the order used by component changes.
    let locked: Option<String> = sqlx::query_scalar(
        "SELECT channel_id FROM temp_voice_channels WHERE guild_id = $1 AND channel_id = $2 FOR UPDATE",
    ).bind(guild).bind(channel).fetch_optional(&mut *tx).await?;
    if locked.is_none() {
        return Ok(());
    }
    let queued: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM temp_voice_acl_reconciliation WHERE guild_id = $1 AND channel_id = $2)",
    ).bind(guild).bind(channel).fetch_one(&mut *tx).await?;
    if !queued {
        return Ok(());
    }
    let transfer = transfer::pending(&mut tx, guild, channel).await?;
    let acl: Room = sqlx::query_as(ROOM_QUERY)
        .bind(guild)
        .bind(channel)
        .fetch_one(&mut *tx)
        .await?;
    let users: Vec<(String, String)> = sqlx::query_as(
        "SELECT user_id, COALESCE(permissions->>'permission_state', to_jsonb(p)->>'permission_state', '')
         FROM temp_voice_permissions p WHERE guild_id = $1 AND channel_id = $2",
    ).bind(guild).bind(channel).fetch_all(&mut *tx).await?;
    let users = users
        .into_iter()
        .map(|(id, state)| snowflake(&id).map(|id| (UserId::new(id), state)))
        .collect::<Result<Vec<_>>>()?;
    tokio::time::timeout(Duration::from_secs(8), async {
        let room = discord_channel(ctx, guild, channel).await?;
        ensure!(
            room.kind == ChannelType::Voice,
            "TempVoice ACL target must be a voice channel"
        );
        let baseline =
            discord_channel(ctx, guild, acl.category.as_deref().unwrap_or(&acl.creator)).await?;
        let expected = desired_overwrites(
            &room,
            &baseline,
            &acl,
            &users,
            ctx.cache.current_user().id,
            transfer.as_ref().map(|move_| move_.former_owner),
        )?;
        if let Some(move_) = &transfer {
            move_.apply(ctx, &room, expected, &users).await?;
        } else {
            let mut current = room.permission_overwrites;
            current.sort_unstable_by_key(overwrite_key);
            if current != expected {
                room.id
                    .edit(&ctx.http, EditChannel::new().permissions(expected))
                    .await?;
            }
        }
        Ok::<(), anyhow::Error>(())
    })
    .await??;
    if transfer.is_some() {
        sqlx::query(
            "UPDATE temp_voice_channels SET settings = settings - 'owner_transfer_event'
                     WHERE guild_id = $1 AND channel_id = $2",
        )
        .bind(guild)
        .bind(channel)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(
        "DELETE FROM temp_voice_acl_reconciliation WHERE guild_id = $1 AND channel_id = $2",
    )
    .bind(guild)
    .bind(channel)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "requires the isolated M-05 PostgreSQL fixture"]
    async fn database_tempvoice_consumes_waiting_flags_and_explicit_acl() {
        let pool = crate::discord::noctis_community::test_pool().await;
        sqlx::query(
            "INSERT INTO temp_voice_creators (guild_id, channel_id, config)
             VALUES ('5116','11','{\"waiting_room_channel_id\":\"14\"}')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO temp_voice_channels (guild_id,channel_id,creator_channel_id,owner_user_id,name,privacy_mode,waiting_room)
             VALUES ('5116','12','11','21','Fixture','locked',true)",
        ).execute(&pool).await.unwrap();
        sqlx::query(
            "INSERT INTO temp_voice_permissions (guild_id,channel_id,user_id,permissions)
             VALUES ('5116','12','22','{\"permission_state\":\"trusted\"}'),
                    ('5116','12','23','{\"permission_state\":\"blocked\"}')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let acl: Room = sqlx::query_as(ROOM_QUERY)
            .bind("5116")
            .bind("12")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(acl.waiting);
        assert_eq!(acl.waiting_channel.as_deref(), Some("14"));
        assert_eq!(
            permission_state(&pool, "5116", "12", "23")
                .await
                .unwrap()
                .as_deref(),
            Some("blocked")
        );
        let mut room = GuildChannel::default();
        room.guild_id = GuildId::new(5116);
        let baseline = room.clone();
        let users = [
            (UserId::new(22), "trusted".to_owned()),
            (UserId::new(23), "blocked".to_owned()),
        ];
        let overwrites =
            desired_overwrites(&room, &baseline, &acl, &users, UserId::new(24), None).unwrap();
        let mask = Permissions::CONNECT;
        assert!(overwrites.iter().any(|entry| entry.kind
            == PermissionOverwriteType::Role(RoleId::new(5116))
            && entry.deny.contains(mask)));
        assert!(overwrites.iter().any(|entry| entry.kind
            == PermissionOverwriteType::Member(UserId::new(22))
            && entry.allow.contains(mask)));
        assert!(overwrites.iter().any(|entry| entry.kind
            == PermissionOverwriteType::Member(UserId::new(23))
            && entry.deny.contains(mask)));
        assert!(overwrites.iter().any(|entry| entry.kind
            == PermissionOverwriteType::Member(UserId::new(24))
            && entry.allow.contains(mask)));

        let mut tx = pool.begin().await.unwrap();
        queue(&mut tx, "5116", "12").await.unwrap();
        queue(&mut tx, "5116", "12").await.unwrap();
        tx.commit().await.unwrap();
        let jobs: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM temp_voice_acl_reconciliation WHERE guild_id = '5116'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(jobs, 1);
    }

    #[test]
    fn override_priority_and_staff_scope_follow_noctis() {
        let rule = Rule {
            owner: true,
            trusted: false,
            everyone: false,
            manager: true,
            moderator: false,
        };
        assert!(!policy_allows(
            &rule,
            (Some(false), Some(true)),
            true,
            true,
            &["manager".into()]
        ));
        assert!(policy_allows(
            &rule,
            (Some(true), Some(false)),
            false,
            false,
            &[]
        ));
        assert!(!policy_allows(&rule, (None, Some(false)), true, false, &[]));
        assert!(!policy_allows(
            &rule,
            (None, None),
            false,
            false,
            &["support".into()]
        ));
        assert!(policy_allows(
            &rule,
            (None, None),
            false,
            false,
            &["manager".into()]
        ));
        assert!(!policy_allows(
            &rule,
            (None, None),
            false,
            false,
            &["moderator".into()]
        ));
    }
}
