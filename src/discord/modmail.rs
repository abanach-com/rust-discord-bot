use anyhow::{Context as _, Result, ensure};
use serenity::{
    all::{
        ChannelId, ChannelType, GuildChannel, GuildId, Message, MessageId, PermissionOverwriteType,
        Permissions, RoleId, UserId,
    },
    builder::{
        CreateAllowedMentions, CreateEmbed, CreateEmbedFooter, CreateMessage, CreateThread,
        EditThread,
    },
    client::Context,
    http::Http,
};

use crate::{
    AppState,
    lua::{LuaAction, LuaEventContext, ModmailOperation},
    storage::{GuildModuleSettings, UpdateModuleSettingsParams},
};

use super::{
    executor::{self, ActionOrigin, parse_snowflake},
    handler::command_denial,
    host_actions::require_target_permissions,
    prefix::guild_channel,
    scheduler::DeliveryAccessContext,
};

const MODULE_ID: &str = "modmail";
const DM_EVENT: &str = "modmail_dm";
const BINDING_MARKER: &str = "RustyBot Modmail v1";
const CASE_NAME_PREFIX: &str = "Modmail case ";
const STAFF_PERMISSIONS: Permissions = Permissions::MANAGE_THREADS;
const BOT_THREAD_PERMISSIONS: Permissions = Permissions::from_bits_retain(
    Permissions::SEND_MESSAGES_IN_THREADS.bits()
        | Permissions::READ_MESSAGE_HISTORY.bits()
        | Permissions::MANAGE_THREADS.bits(),
);

pub(super) async fn handle_dm(ctx: &Context, state: &AppState, message: &Message) -> Result<()> {
    let Some((guild, operation)) = parse_dm_request(&message.content) else {
        return Ok(());
    };
    if state
        .config
        .discord_dev_guild_id
        .is_some_and(|id| id != guild.get())
    {
        return Ok(());
    }
    let guild_id = guild.to_string();
    let user_id = message.author.id.to_string();
    if !state
        .rate_limiter
        .check_action("modmail_ingress", &user_id, None)
        .allowed
    {
        return Ok(());
    }

    let Some(settings) = enabled_settings(state, &guild_id).await? else {
        return Ok(());
    };
    let Some(manifest) = state.scripts.manifest(MODULE_ID).await else {
        return Ok(());
    };
    if !manifest.events.iter().any(|name| name == DM_EVENT) {
        return Ok(());
    }

    // Only the guild explicitly addressed by this DM may receive its contents.
    let member = guild.member(&ctx.http, message.author.id).await?;
    let origin = ActionOrigin {
        guild_id: Some(guild),
        channel_id: Some(message.channel_id),
        actor_id: Some(message.author.id),
        actor_permissions: Permissions::empty(),
        actor_roles: member.roles,
        app_permissions: Permissions::empty(),
        enforce_actor_permissions: false,
        interaction_id: None,
    };
    ensure_dm(&ctx.http, &origin, message.channel_id, message.author.id).await?;
    if command_denial(ctx, state, &origin, MODULE_ID, "modmail_dm", "en")
        .await
        .is_some()
    {
        return Ok(());
    }

    let event = LuaEventContext {
        name: DM_EVENT.to_owned(),
        guild_id: Some(guild_id),
        channel_id: Some(message.channel_id.to_string()),
        actor_id: Some(user_id),
        data: serde_json::to_value(&operation)?,
        config: settings.config,
    };
    let actions = state
        .scripts
        .execute_event(MODULE_ID, DM_EVENT, event)
        .await?;
    let Some(action) = actions.iter().find(|action| {
        let LuaAction::Modmail {
            operation: candidate,
        } = action
        else {
            return false;
        };
        *candidate == operation
    }) else {
        return Ok(());
    };
    if let Some(receipt) = executor::execute_action(ctx, state, MODULE_ID, &origin, action).await? {
        message
            .channel_id
            .send_message(&ctx.http, outgoing(&receipt))
            .await?;
    }
    Ok(())
}

pub(super) async fn execute(
    ctx: &Context,
    state: &AppState,
    module_id: &str,
    origin: &ActionOrigin,
    guild_id: GuildId,
    operation: &ModmailOperation,
) -> Result<Option<String>> {
    ensure!(
        module_id == MODULE_ID,
        "modmail action is restricted to the modmail module"
    );
    let actor = origin.actor_id.context("missing modmail actor")?;
    if let ModmailOperation::Setup { staff_channel_id } = operation {
        ensure_staff_owner(&ctx.http, origin, actor).await?;
        let access = DeliveryAccessContext::fetch(&ctx.http, guild_id, actor).await?;
        let target = guild_channel(
            &ctx.http,
            guild_id,
            ChannelId::new(parse_snowflake(staff_channel_id)?),
        )
        .await?;
        ensure_private_parent(&target)?;
        require_target_permissions(
            &access,
            &target,
            STAFF_PERMISSIONS,
            BOT_THREAD_PERMISSIONS | Permissions::CREATE_PRIVATE_THREADS | Permissions::EMBED_LINKS,
        )?;
        let guild = guild_id.to_string();
        let actor = actor.to_string();
        let mut config = state
            .storage
            .get_module_settings(&guild, MODULE_ID)
            .await?
            .and_then(|settings| settings.config.as_object().cloned())
            .unwrap_or_default();
        config.insert(
            "staff_channel_id".to_owned(),
            serde_json::json!(target.id.to_string()),
        );
        state
            .storage
            .update_module_settings_with_audit(UpdateModuleSettingsParams {
                guild_id: &guild,
                module_id: MODULE_ID,
                enabled: true,
                config: serde_json::Value::Object(config),
                actor_id: Some(&actor),
                audit_event: "modmail_staff_channel_set",
                audit_data: serde_json::json!({"channel_id": target.id.to_string()}),
            })
            .await?;
        return Ok(Some("Modmail staff channel configured.".to_owned()));
    }
    let source = origin
        .channel_id
        .context("missing modmail source channel")?;
    let settings = enabled_settings(state, &guild_id.to_string())
        .await?
        .context("modmail is disabled for this server")?;
    let id = settings
        .config
        .get("staff_channel_id")
        .and_then(serde_json::Value::as_str)
        .context("modmail staff channel is not configured")?;
    let access = DeliveryAccessContext::fetch(&ctx.http, guild_id, actor).await?;
    let parent = guild_channel(&ctx.http, guild_id, ChannelId::new(parse_snowflake(id)?)).await?;
    ensure_private_parent(&parent)?;
    let http = &*ctx.http;

    let response = match operation {
        ModmailOperation::Setup { .. } => unreachable!("setup is handled before active settings"),
        ModmailOperation::Open { content } => {
            ensure_dm(http, origin, source, actor).await?;
            require_bot(
                &access,
                &parent,
                BOT_THREAD_PERMISSIONS
                    | Permissions::CREATE_PRIVATE_THREADS
                    | Permissions::EMBED_LINKS,
            )?;
            let thread = parent
                .id
                .create_thread(
                    http,
                    CreateThread::new("Modmail case")
                        .kind(ChannelType::PrivateThread)
                        .invitable(false),
                )
                .await?;
            if let Err(error) = open_case(http, thread.id, actor, content).await {
                if let Err(cleanup_error) = thread.id.delete(http).await {
                    tracing::error!(
                        ?cleanup_error,
                        "could not roll back incomplete modmail thread"
                    );
                }
                return Err(error);
            }
            Some(format!(
                "Modmail case opened. Continue here with `!modmail {guild_id} {} <message>`.",
                thread.id
            ))
        }
        ModmailOperation::Relay { thread_id, content } => {
            ensure_dm(http, origin, source, actor).await?;
            require_bot(&access, &parent, BOT_THREAD_PERMISSIONS)?;
            let thread =
                guild_channel(http, guild_id, ChannelId::new(parse_snowflake(thread_id)?)).await?;
            let recipient = case_recipient(http, &parent, &thread, access.bot_user_id).await?;
            ensure!(
                recipient == actor,
                "the sender does not own this modmail case"
            );
            thread.id.send_message(http, outgoing(content)).await?;
            Some("Your message was delivered to the modmail case.".to_owned())
        }
        ModmailOperation::Reply { .. } | ModmailOperation::Close => {
            ensure_staff_owner(http, origin, actor).await?;
            require_target_permissions(
                &access,
                &parent,
                STAFF_PERMISSIONS,
                BOT_THREAD_PERMISSIONS,
            )?;
            let thread = guild_channel(http, guild_id, source).await?;
            let recipient = case_recipient(http, &parent, &thread, access.bot_user_id).await?;
            if let ModmailOperation::Reply { content } = operation {
                let member = guild_id.member(http, recipient).await?;
                member
                    .user
                    .direct_message(
                        http,
                        outgoing(&format!("Modmail reply (case {}):\n{content}", thread.id)),
                    )
                    .await?;
                Some("Modmail reply delivered.".to_owned())
            } else {
                thread
                    .id
                    .edit_thread(http, EditThread::new().locked(true).archived(true))
                    .await?;
                Some("Modmail case closed.".to_owned())
            }
        }
    };
    Ok(response)
}

async fn ensure_staff_owner(http: &Http, origin: &ActionOrigin, actor: UserId) -> Result<()> {
    ensure!(
        origin.enforce_actor_permissions,
        "staff modmail action requires an interactive command"
    );
    let application = http.get_current_application_info().await?;
    ensure!(
        application
            .owner
            .as_ref()
            .is_some_and(|owner| owner.id == actor)
            || application
                .team
                .as_ref()
                .is_some_and(|team| team.owner_user_id == actor),
        "only the Discord application owner can operate staff modmail"
    );
    Ok(())
}

async fn enabled_settings(state: &AppState, guild_id: &str) -> Result<Option<GuildModuleSettings>> {
    Ok(state
        .storage
        .get_module_settings(guild_id, MODULE_ID)
        .await?
        .filter(|settings| settings.enabled))
}

fn parse_dm_request(message: &str) -> Option<(GuildId, ModmailOperation)> {
    let tail = message.strip_prefix("!modmail ")?;
    let (guild, tail) = tail.trim_start().split_once(char::is_whitespace)?;
    let guild = GuildId::new(parse_snowflake(guild).ok()?);
    let (selector, content) = tail.trim_start().split_once(char::is_whitespace)?;
    let content = content.trim().to_owned();
    let operation = if selector == "open" {
        ModmailOperation::Open { content }
    } else {
        let thread_id = parse_snowflake(selector).ok()?.to_string();
        ModmailOperation::Relay { thread_id, content }
    };
    let action = LuaAction::Modmail {
        operation: operation.clone(),
    };
    action.validate().ok()?;
    Some((guild, operation))
}

async fn ensure_dm(
    http: &Http,
    origin: &ActionOrigin,
    source: ChannelId,
    actor: UserId,
) -> Result<()> {
    ensure!(
        !origin.enforce_actor_permissions,
        "modmail intake requires a direct message"
    );
    let channel = http
        .get_channel(source)
        .await?
        .private()
        .context("modmail source is not a direct message")?;
    ensure!(
        channel.recipient.id == actor,
        "direct message sender does not match the recipient"
    );
    Ok(())
}

fn ensure_private_parent(channel: &GuildChannel) -> Result<()> {
    let everyone = PermissionOverwriteType::Role(RoleId::new(channel.guild_id.get()));
    ensure!(
        channel.kind == ChannelType::Text
            && channel
                .permission_overwrites
                .iter()
                .any(|overwrite| overwrite.kind == everyone
                    && overwrite.deny.contains(Permissions::VIEW_CHANNEL)
                    && !overwrite.allow.contains(Permissions::VIEW_CHANNEL)),
        "modmail requires a private staff text channel"
    );
    Ok(())
}

fn require_bot(
    access: &DeliveryAccessContext,
    target: &GuildChannel,
    required: Permissions,
) -> Result<()> {
    let bot = super::prefix::permissions(access, target).1;
    ensure!(
        bot.contains(required | Permissions::VIEW_CHANNEL),
        "the bot cannot manage modmail here"
    );
    Ok(())
}

fn outgoing(content: &str) -> CreateMessage {
    CreateMessage::new()
        .content(content)
        .allowed_mentions(CreateAllowedMentions::new())
}

async fn open_case(http: &Http, thread: ChannelId, actor: UserId, content: &str) -> Result<()> {
    let binding = CreateEmbed::new()
        .title("Modmail case")
        .field("Sender", actor.to_string(), false)
        .footer(CreateEmbedFooter::new(BINDING_MARKER));
    let message = thread
        .send_message(http, outgoing(content).embed(binding))
        .await?;
    thread
        .edit_thread(
            http,
            EditThread::new().name(format!("{CASE_NAME_PREFIX}{}", message.id)),
        )
        .await?;
    Ok(())
}

async fn case_recipient(
    http: &Http,
    parent: &GuildChannel,
    thread: &GuildChannel,
    bot: UserId,
) -> Result<UserId> {
    ensure!(
        thread.kind == ChannelType::PrivateThread
            && thread.parent_id == Some(parent.id)
            && thread.guild_id == parent.guild_id
            && thread.owner_id == Some(bot)
            && thread
                .thread_metadata
                .as_ref()
                .is_some_and(|meta| !meta.locked && !meta.invitable),
        "modmail case is closed or does not belong to this server"
    );
    let anchor = thread
        .name
        .strip_prefix(CASE_NAME_PREFIX)
        .context("missing modmail case anchor")?;
    let message = thread
        .id
        .message(http, MessageId::new(parse_snowflake(anchor)?))
        .await?;
    binding_recipient(&message, bot, thread.id)
        .context("missing or ambiguous host modmail case binding")
}

fn binding_recipient(message: &Message, bot: UserId, thread: ChannelId) -> Option<UserId> {
    if message.author.id != bot || message.webhook_id.is_some() || message.channel_id != thread {
        return None;
    }
    let [embed] = message.embeds.as_slice() else {
        return None;
    };
    if embed.footer.as_ref()?.text != BINDING_MARKER {
        return None;
    }
    let [field] = embed.fields.as_slice() else {
        return None;
    };
    (field.name == "Sender").then_some(())?;
    parse_snowflake(&field.value).ok().map(UserId::new)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn dm_requires_explicit_tenant_and_routes_only_open_or_relay() {
        assert!(parse_dm_request("private message").is_none());
        assert!(parse_dm_request("!modmail open hello").is_none());
        assert!(parse_dm_request("!modmail 0 open hello").is_none());
        assert!(parse_dm_request("!modmail 42 0 hello").is_none());
        let (guild, operation) = parse_dm_request("!modmail 42 43 hello staff").unwrap();
        assert_eq!(guild, GuildId::new(42));
        assert_eq!(
            serde_json::to_value(operation).unwrap(),
            json!({"op":"relay","thread_id":"43","content":"hello staff"})
        );
    }

    #[test]
    fn forged_wrong_thread_and_duplicate_bindings_fail_closed() {
        let bot = UserId::new(42);
        let thread = ChannelId::new(43);
        let pin: Message = serde_json::from_value(json!({
            "id": "44", "channel_id": "43", "author": {"id":"42","username":"bot","discriminator":"0","bot":true},
            "content": "", "timestamp": "2020-01-01T00:00:00Z", "tts": false, "mention_everyone": false,
            "mentions": [], "mention_roles": [], "attachments": [], "embeds": [{
                "type":"rich","footer":{"text":BINDING_MARKER},"fields":[{"name":"Sender","value":"45","inline":false}]
            }],
            "pinned": true, "type":0
        })).unwrap();
        assert_eq!(binding_recipient(&pin, bot, thread), Some(UserId::new(45)));
        assert_eq!(binding_recipient(&pin, UserId::new(41), thread), None);
        assert_eq!(binding_recipient(&pin, bot, ChannelId::new(40)), None);
        let mut duplicate = pin;
        duplicate.embeds.push(duplicate.embeds[0].clone());
        assert_eq!(binding_recipient(&duplicate, bot, thread), None);
    }
}
