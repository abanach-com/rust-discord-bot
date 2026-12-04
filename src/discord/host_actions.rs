use std::collections::BTreeSet;

use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json};
use serenity::{
    all::{
        ChannelId, ChannelType, GuildChannel, GuildId, PermissionOverwrite,
        PermissionOverwriteType, Permissions, RoleId, UserId,
    },
    builder::{
        CreateAllowedMentions, CreateAttachment, CreateChannel, CreateEmbed, CreateMessage,
        EditChannel,
    },
    client::Context,
    http::Http,
};

use crate::{
    AppState,
    lua::{
        LogCategory, LogEmbed, LuaAction, TempVoiceOperation, VoiceOverwriteTarget,
        host_actions::{VOICE_OVERWRITE_BITS, escape_mentions, voice_overwrite_permissions},
    },
};

use super::{
    card,
    executor::{self, ActionOrigin, parse_snowflake},
    modmail, noctis_catalog, poe_commands,
    prefix::{guild_channel, permissions},
    scheduler::{DeliveryAccessContext, ensure_channel_access_with_context},
    tempvoice_commands,
};

pub(super) async fn execute(
    ctx: &Context,
    state: &AppState,
    module_id: &str,
    origin: &ActionOrigin,
    action: &LuaAction,
) -> Result<Option<String>> {
    match action {
        LuaAction::TempVoice { .. } => ensure!(
            module_id == "tempvoice" && origin.enforce_actor_permissions,
            "voice management requires an interactive tempvoice command"
        ),
        LuaAction::LogEmbed { .. } => ensure!(
            module_id == "logging",
            "rich log dispatch is restricted to logging"
        ),
        LuaAction::Modmail { .. } => ensure!(
            module_id == "modmail",
            "modmail is restricted to the modmail module"
        ),
        LuaAction::Poe { .. } => ensure!(
            module_id == "poe_economy" && origin.enforce_actor_permissions,
            "PoE operations require an interactive poe_economy command"
        ),
        LuaAction::MemberLinks { .. } => ensure!(
            module_id == "memberlinks" && origin.enforce_actor_permissions,
            "PoE profiles require an interactive memberlinks command"
        ),
        LuaAction::NoctisCatalog { .. } => ensure!(
            module_id == "noctis_compat" && origin.enforce_actor_permissions,
            "catalogue reads require an interactive Noctis compatibility command"
        ),
        LuaAction::RenderCard { .. } => ensure!(
            origin.enforce_actor_permissions,
            "card delivery requires an interactive command"
        ),
        _ => unreachable!("executor only dispatches host action variants here"),
    }
    action.validate().map_err(anyhow::Error::msg)?;
    let guild_id = origin.guild_id.context("this action requires a server")?;
    let guild = guild_id.to_string();
    let actor = origin.actor_id.map(|id| id.to_string());
    let action_key = action.policy_action_key();

    state
        .storage
        .record_audit(
            Some(&guild),
            actor.as_deref(),
            module_id,
            "host_action_requested",
            json!({"action":action_key}),
        )
        .await?;

    let result = match action {
        LuaAction::TempVoice {
            operation: TempVoiceOperation::EditOwned { name, user_limit },
        } => {
            tempvoice_commands::edit_owned_room(
                ctx,
                state,
                guild_id,
                interactive_actor(origin)?,
                name.as_deref(),
                *user_limit,
            )
            .await
        }
        LuaAction::TempVoice { operation } => execute_voice(ctx, origin, guild_id, operation).await,
        LuaAction::LogEmbed { categories, embed } => {
            dispatch_logs(ctx, state, module_id, origin, guild_id, categories, embed).await
        }
        LuaAction::Modmail { operation } => {
            modmail::execute(ctx, state, module_id, origin, guild_id, operation).await
        }
        LuaAction::Poe { game, operation } => {
            poe_commands::execute(
                state,
                guild_id,
                interactive_actor(origin)?,
                *game,
                operation,
            )
            .await
        }
        LuaAction::MemberLinks { operation } => {
            poe_commands::member_links(state, guild_id, interactive_actor(origin)?, operation).await
        }
        LuaAction::NoctisCatalog { operation } => {
            noctis_catalog::execute(state, guild_id, origin.actor_permissions, operation).await
        }
        LuaAction::RenderCard { svg } => send_card(ctx, origin, guild_id, svg).await,
        _ => unreachable!("executor only dispatches host action variants here"),
    };

    let data = json!({"action":action_key,"dispatched":result.is_ok()});
    if let Err(error) = state
        .storage
        .record_audit(
            Some(&guild),
            actor.as_deref(),
            module_id,
            "host_action_finished",
            data,
        )
        .await
    {
        tracing::error!(action_key, ?error, "host action completion audit failed");
    }
    result
}

fn interactive_actor(origin: &ActionOrigin) -> Result<UserId> {
    ensure!(
        origin.enforce_actor_permissions,
        "this action requires an interactive command"
    );
    origin.actor_id.context("missing actor for host action")
}

fn require_permissions(actual: Permissions, required: Permissions) -> Result<()> {
    ensure!(
        actual.contains(Permissions::ADMINISTRATOR) || actual.contains(required),
        "required server permissions are unavailable"
    );
    Ok(())
}

pub(super) fn require_target_permissions(
    access: &DeliveryAccessContext,
    target: &GuildChannel,
    actor_required: Permissions,
    bot_required: Permissions,
) -> Result<()> {
    ensure!(
        target.guild_id == access.guild_id,
        "channel belongs to a different server"
    );
    let (actor, bot) = permissions(access, target);
    require_permissions(actor, actor_required | Permissions::VIEW_CHANNEL)?;
    require_permissions(bot, bot_required | Permissions::VIEW_CHANNEL)
}

async fn execute_voice(
    ctx: &Context,
    origin: &ActionOrigin,
    guild_id: GuildId,
    operation: &TempVoiceOperation,
) -> Result<Option<String>> {
    let actor = interactive_actor(origin)?;
    let http = &*ctx.http;
    let access = DeliveryAccessContext::fetch(http, guild_id, actor).await?;
    use Permissions as P;
    use TempVoiceOperation as Op;

    match operation {
        Op::EditOwned { .. } => unreachable!("owner edits use the TempVoice registry"),
        Op::Create {
            name,
            category_id,
            user_limit,
        } => {
            let mut builder = CreateChannel::new(name).kind(ChannelType::Voice);
            if let Some(id) = category_id {
                let category =
                    guild_channel(http, guild_id, ChannelId::new(parse_snowflake(id)?)).await?;
                ensure!(
                    category.kind == ChannelType::Category,
                    "voice parent must be a category"
                );
                require_target_permissions(
                    &access,
                    &category,
                    P::MANAGE_CHANNELS,
                    P::MANAGE_CHANNELS,
                )?;
                builder = builder.category(category.id);
            } else {
                let actor_permissions = access.guild.member_permissions(&access.actor_member);
                let bot_permissions = access.guild.member_permissions(&access.bot_member);
                require_permissions(actor_permissions, P::MANAGE_CHANNELS)?;
                require_permissions(bot_permissions, P::MANAGE_CHANNELS)?;
            }
            if let Some(limit) = user_limit {
                builder = builder.user_limit(u32::from(*limit));
            }
            let room = guild_id.create_channel(http, builder).await?;
            Ok(Some(format!("Voice channel created: <#{}>", room.id)))
        }
        Op::Edit {
            channel_id,
            name,
            user_limit,
        } => {
            let channel = voice_channel(http, guild_id, channel_id).await?;
            require_target_permissions(&access, &channel, P::MANAGE_CHANNELS, P::MANAGE_CHANNELS)?;
            let mut edit = EditChannel::new();
            if let Some(name) = name {
                edit = edit.name(name);
            }
            if let Some(limit) = user_limit {
                edit = edit.user_limit(u32::from(*limit));
            }
            channel.id.edit(http, edit).await?;
            Ok(None)
        }
        Op::Delete { channel_id } => {
            let channel = voice_channel(http, guild_id, channel_id).await?;
            require_target_permissions(&access, &channel, P::MANAGE_CHANNELS, P::MANAGE_CHANNELS)?;
            channel.id.delete(http).await?;
            Ok(None)
        }
        Op::Move { user_id, .. } | Op::Disconnect { user_id } => {
            let target = UserId::new(parse_snowflake(user_id)?);
            executor::ensure_member_hierarchy(ctx, guild_id, Some(actor), target).await?;
            let source = ctx
                .cache
                .guild(guild_id)
                .and_then(|guild| {
                    guild
                        .voice_states
                        .get(&target)
                        .and_then(|state| state.channel_id)
                })
                .context("member is not in an available voice channel")?;
            let source = voice_channel(http, guild_id, &source.to_string()).await?;
            require_target_permissions(&access, &source, P::MOVE_MEMBERS, P::MOVE_MEMBERS)?;
            if let Op::Move { channel_id, .. } = operation {
                let destination = voice_channel(http, guild_id, channel_id).await?;
                require_target_permissions(
                    &access,
                    &destination,
                    P::MOVE_MEMBERS | P::CONNECT,
                    P::MOVE_MEMBERS | P::CONNECT,
                )?;
                let target_member = guild_id.member(http, target).await?;
                let target_permissions = super::scheduler::calculate_effective_channel_permissions(
                    &access.guild,
                    &target_member.roles,
                    target,
                    &destination,
                );
                require_permissions(target_permissions, P::VIEW_CHANNEL | P::CONNECT)?;
                guild_id.move_member(http, target, destination.id).await?;
            } else {
                guild_id.disconnect_member(http, target).await?;
            }
            Ok(None)
        }
        Op::Overwrite {
            channel_id,
            target,
            allow,
            deny,
        } => {
            let channel = voice_channel(http, guild_id, channel_id).await?;
            let allow = voice_overwrite_permissions(allow).map_err(anyhow::Error::msg)?;
            let deny = voice_overwrite_permissions(deny).map_err(anyhow::Error::msg)?;
            let required = P::MANAGE_ROLES | allow | deny;
            require_target_permissions(&access, &channel, required, required)?;
            let kind = match target {
                VoiceOverwriteTarget::Role { id } => {
                    let role_id = RoleId::new(parse_snowflake(id)?);
                    let role = executor::ensure_role_hierarchy_with_role(
                        ctx,
                        guild_id,
                        Some(actor),
                        role_id,
                    )
                    .await?;
                    ensure_voice_overwrite_role_is_unprivileged(role.permissions)?;
                    PermissionOverwriteType::Role(role_id)
                }
                VoiceOverwriteTarget::Member { id } => {
                    let user = UserId::new(parse_snowflake(id)?);
                    executor::ensure_member_hierarchy(ctx, guild_id, Some(actor), user).await?;
                    PermissionOverwriteType::Member(user)
                }
            };
            let previous = channel
                .permission_overwrites
                .iter()
                .find(|overwrite| overwrite.kind == kind);
            if let Some(previous) = previous {
                let previous_voice_bits = (previous.allow | previous.deny) & VOICE_OVERWRITE_BITS;
                require_target_permissions(
                    &access,
                    &channel,
                    previous_voice_bits,
                    previous_voice_bits,
                )?;
            }
            let overwrite = PermissionOverwrite {
                kind,
                allow: allow | previous.map_or(P::empty(), |p| p.allow - VOICE_OVERWRITE_BITS),
                deny: deny | previous.map_or(P::empty(), |p| p.deny - VOICE_OVERWRITE_BITS),
            };
            if overwrite.allow.is_empty() && overwrite.deny.is_empty() {
                if previous.is_some() {
                    channel.id.delete_permission(http, kind).await?;
                }
            } else {
                channel.id.create_permission(http, overwrite).await?;
            }
            Ok(None)
        }
    }
}

fn ensure_voice_overwrite_role_is_unprivileged(permissions: Permissions) -> Result<()> {
    ensure!(
        !super::reaction_roles::is_privileged_role_permissions(permissions),
        "voice overwrites cannot target privileged roles"
    );
    Ok(())
}

async fn voice_channel(http: &Http, guild_id: GuildId, id: &str) -> Result<GuildChannel> {
    let channel = guild_channel(http, guild_id, ChannelId::new(parse_snowflake(id)?)).await?;
    ensure!(
        channel.kind == ChannelType::Voice,
        "target is not a voice channel"
    );
    Ok(channel)
}

async fn dispatch_logs(
    ctx: &Context,
    state: &AppState,
    module_id: &str,
    origin: &ActionOrigin,
    guild_id: GuildId,
    categories: &[LogCategory],
    embed: &LogEmbed,
) -> Result<Option<String>> {
    let guild = guild_id.to_string();
    let Some(settings) = state
        .storage
        .get_module_settings(&guild, "logging")
        .await?
        .filter(|settings| settings.enabled)
    else {
        return Ok(None);
    };
    let destinations = log_destinations(&settings.config, categories)?;
    if destinations.is_empty() {
        return Ok(None);
    }

    let http = &*ctx.http;
    let access = if origin.enforce_actor_permissions {
        let actor = interactive_actor(origin)?;
        require_permissions(origin.actor_permissions, Permissions::MANAGE_GUILD)?;
        Some(DeliveryAccessContext::fetch(http, guild_id, actor).await?)
    } else {
        None
    };
    let guild_state = guild_id.to_partial_guild(http).await?;
    let bot_id = ctx.cache.current_user().id;
    let bot = guild_id.member(http, bot_id).await?;
    let required =
        Permissions::VIEW_CHANNEL | Permissions::SEND_MESSAGES | Permissions::EMBED_LINKS;
    for id in &destinations {
        let channel = guild_channel(http, guild_id, *id).await?;
        ensure!(
            matches!(channel.kind, ChannelType::Text | ChannelType::News),
            "log destination must be a text channel"
        );
        if let Some(access) = &access {
            require_target_permissions(access, &channel, required, required)?;
        } else {
            let bot_permissions = super::scheduler::calculate_effective_channel_permissions(
                &guild_state,
                &bot.roles,
                bot.user.id,
                &channel,
            );
            require_permissions(bot_permissions, required)?;
        }
    }

    let embed = make_embed(embed)?;
    let mut dispatched = 0;
    for destination in &destinations {
        let message = CreateMessage::new()
            .embed(embed.clone())
            .allowed_mentions(CreateAllowedMentions::new());
        if let Err(error) = destination.send_message(http, message).await {
            tracing::warn!(?error, "rich log delivery failed");
        } else {
            dispatched += 1;
        }
    }
    state
        .storage
        .record_audit(
            Some(&guild),
            None,
            module_id,
            "log_embed_dispatch",
            json!({"dispatched": dispatched, "destinations": destinations.len()}),
        )
        .await?;
    ensure!(
        dispatched == destinations.len(),
        "a configured log destination rejected delivery"
    );
    Ok(None)
}

fn log_destinations(config: &Value, categories: &[LogCategory]) -> Result<BTreeSet<ChannelId>> {
    let mut destinations = BTreeSet::new();
    for category in categories {
        let value = match config.get("probot_channels") {
            Some(routes) => routes.get(category.key()),
            None => config.get("log_channel_id"),
        };
        if let Some(value) = value.filter(|value| !value.is_null()) {
            let id = value.as_str().context("log destination must be a string")?;
            destinations.insert(ChannelId::new(parse_snowflake(id)?));
        }
    }
    Ok(destinations)
}

fn make_embed(embed: &LogEmbed) -> Result<CreateEmbed> {
    let title = escape_mentions(&embed.title);
    let mut length = title.chars().count();
    ensure!(length <= 256, "escaped log title is too long");
    let mut built = CreateEmbed::new().title(title);
    if let Some(description) = &embed.description {
        let text = escape_mentions(description);
        let count = text.chars().count();
        ensure!(count <= 4096, "escaped log description is too long");
        length += count;
        built = built.description(text);
    }
    if let Some(color) = embed.color {
        built = built.color(color);
    }
    for field in &embed.fields {
        let name = escape_mentions(&field.name);
        let value = escape_mentions(&field.value);
        let name_len = name.chars().count();
        let value_len = value.chars().count();
        ensure!(
            name_len <= 256 && value_len <= 1024,
            "escaped log field is too long"
        );
        length += name_len + value_len;
        built = built.field(name, value, field.inline);
    }
    ensure!(
        length <= 6000,
        "escaped log embed exceeds Discord's character limit"
    );
    Ok(built)
}

async fn send_card(
    ctx: &Context,
    origin: &ActionOrigin,
    guild_id: GuildId,
    svg: &str,
) -> Result<Option<String>> {
    let actor = interactive_actor(origin)?;
    let channel_id = origin
        .channel_id
        .context("card output requires a server channel")?;
    let access = DeliveryAccessContext::fetch(&ctx.http, guild_id, actor).await?;
    ensure_channel_access_with_context(&ctx.http, &access, channel_id, false).await?;
    let channel = guild_channel(&ctx.http, guild_id, channel_id).await?;
    let parent = super::prefix::permission_channel(&ctx.http, &channel).await?;
    require_target_permissions(
        &access,
        &parent,
        Permissions::ATTACH_FILES,
        Permissions::ATTACH_FILES,
    )?;
    let png = card::render(svg.to_owned()).await?;
    channel_id
        .send_message(
            &ctx.http,
            CreateMessage::new()
                .add_file(CreateAttachment::bytes(png, "card.png"))
                .allowed_mentions(CreateAllowedMentions::new()),
        )
        .await?;
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lua::LogField;

    #[test]
    fn voice_overwrites_reject_privileged_role_permissions() {
        let ordinary = Permissions::VIEW_CHANNEL | Permissions::CONNECT;
        assert!(ensure_voice_overwrite_role_is_unprivileged(ordinary).is_ok());
        for privileged in [
            Permissions::ADMINISTRATOR,
            Permissions::MANAGE_ROLES,
            Permissions::MANAGE_CHANNELS,
            Permissions::MODERATE_MEMBERS,
        ] {
            assert!(ensure_voice_overwrite_role_is_unprivileged(ordinary | privileged).is_err());
        }
    }

    #[test]
    fn log_routes_are_configured_and_deduplicated() {
        let config = json!({"log_channel_id":"81","probot_channels":{"member":"42","role":"42","voice":"43"}});
        assert_eq!(
            log_destinations(
                &config,
                &[LogCategory::Member, LogCategory::Role, LogCategory::Server]
            )
            .unwrap(),
            BTreeSet::from([ChannelId::new(42)])
        );
        assert!(log_destinations(&json!({"log_channel_id":42}), &[LogCategory::Member]).is_err());
    }

    #[test]
    fn embed_escapes_mentions_and_enforces_expanded_size() {
        let mut embed = LogEmbed {
            title: "@everyone".into(),
            description: None,
            color: None,
            fields: vec![LogField {
                name: "Member".into(),
                value: "<@42>".into(),
                inline: false,
            }],
        };
        let result = serde_json::to_value(make_embed(&embed).unwrap()).unwrap();
        assert_eq!(result["title"], "@\u{200B}everyone");
        assert_eq!(result["fields"][0]["value"], "<@\u{200B}42>");
        embed.title = "@".repeat(256);
        assert!(make_embed(&embed).is_err());
    }
}
