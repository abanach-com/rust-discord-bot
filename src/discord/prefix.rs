use anyhow::{Context as _, Result, anyhow, ensure};
use serde_json::{Map, Value, json};
use serenity::{
    all::{ChannelId, ChannelType, GuildChannel, GuildId, Message, Permissions, RoleId, UserId},
    client::Context,
    http::Http,
};

use crate::{
    AppState,
    lua::{
        LuaCommandOption, LuaCommandRoute, LuaEngine, LuaInstallationContext,
        LuaInteractionContext, LuaOptionKind,
    },
    storage::{Storage, UpdateModuleSettingsParams},
};

use super::{
    executor::{self, ActionOrigin, CommandDelivery},
    handler::{LuaCommandResult, LuaInvocation, invoke_lua_command},
    scheduler::{DeliveryAccessContext, calculate_effective_channel_permissions},
};

const SETTINGS_ID: &str = "host.command_router";

pub(super) async fn set_enabled(
    storage: &Storage,
    guild_id: &str,
    actor_id: &str,
    enabled: bool,
) -> Result<()> {
    storage
        .update_module_settings_with_audit(UpdateModuleSettingsParams {
            guild_id,
            module_id: SETTINGS_ID,
            enabled,
            config: json!({}),
            actor_id: Some(actor_id),
            audit_event: "prefix_bridge_updated",
            audit_data: json!({ "enabled": enabled }),
        })
        .await?;
    Ok(())
}

async fn is_enabled(storage: &Storage, guild_id: &str) -> Result<bool> {
    Ok(storage
        .get_module_settings(guild_id, SETTINGS_ID)
        .await?
        .is_some_and(|settings| settings.enabled))
}

pub(super) async fn handle(
    ctx: &Context,
    state: &AppState,
    message: &Message,
    guild: GuildId,
) -> Result<()> {
    if state
        .config
        .discord_dev_guild_id
        .is_some_and(|id| id != guild.get())
    {
        return Ok(());
    }
    let Some(input) = message.content.strip_prefix('!') else {
        return Ok(());
    };
    let root_end = input.find(char::is_whitespace).unwrap_or(input.len());
    let root = input[..root_end].to_ascii_lowercase();
    if root.is_empty() || root.len() > 32 {
        return Ok(());
    }

    let tail = input[root_end..].trim_start();
    let Some((route, arguments)) = resolve_route(&state.scripts, &root, tail).await else {
        return Ok(());
    };
    let definition = route.definition();

    if !definition
        .resolved_contexts()
        .contains(&LuaInteractionContext::Guild)
        || !definition
            .resolved_integration_types()
            .contains(&LuaInstallationContext::Guild)
    {
        return Ok(());
    }

    let guild_id = guild.to_string();
    let actor_id = message.author.id.to_string();
    // Bound permission lookups before charging the shared command quota.
    let rate = state
        .rate_limiter
        .check_action("prefix_ingress", &actor_id, Some(&guild_id));
    if !rate.allowed || !is_enabled(&state.storage, &guild_id).await? {
        return Ok(());
    }

    let access = DeliveryAccessContext::fetch(&ctx.http, guild, message.author.id).await?;
    let channel = guild_channel(&ctx.http, guild, message.channel_id).await?;
    let parent = permission_channel(&ctx.http, &channel).await?;
    let (actor_permissions, app_permissions) = permissions(&access, &parent);
    if !actor_permissions
        .contains(Permissions::VIEW_CHANNEL | Permissions::USE_APPLICATION_COMMANDS)
        || !app_permissions.contains(Permissions::VIEW_CHANNEL)
        || (definition.nsfw && !parent.nsfw)
    {
        return Ok(());
    }
    let origin = ActionOrigin {
        guild_id: Some(guild),
        channel_id: Some(message.channel_id),
        actor_id: Some(message.author.id),
        actor_permissions,
        actor_roles: access.actor_member.roles.clone(),
        app_permissions,
        enforce_actor_permissions: true,
        // Discord snowflakes are unique across invocations, including message commands.
        interaction_id: Some(message.id.to_string()),
    };
    let locale = &access.guild.preferred_locale;
    let delivery = CommandDelivery::Prefix(message);
    let options = match arguments.parse(&definition.options) {
        Ok(options) => options,
        Err(_) => {
            return delivery
                .reply(
                    ctx,
                    "Invalid command arguments. Check the slash command for its options.",
                    true,
                )
                .await;
        }
    };
    if validate_ids(&ctx.http, &access, message, &definition.options, &options)
        .await
        .is_err()
    {
        return delivery
            .reply(
                ctx,
                "A command argument is unavailable in this server.",
                true,
            )
            .await;
    }

    let input = LuaInvocation {
        origin: &origin,
        user: &message.author,
        locale,
        options,
        route: &route,
    };
    match invoke_lua_command(ctx, state, input).await? {
        LuaCommandResult::Denied(reason) => delivery.reply(ctx, &reason, true).await,
        LuaCommandResult::Actions(actions) => {
            executor::run_command_actions(
                ctx,
                state,
                &delivery,
                route.module_id(),
                &origin,
                &actions,
                None,
            )
            .await
        }
    }
}

enum PrefixArguments<'a> {
    Manifest(&'a str),
    NoctisReminder(&'a str),
}

impl PrefixArguments<'_> {
    fn parse(self, definitions: &[LuaCommandOption]) -> Result<Value> {
        match self {
            Self::Manifest(input) => parse_options(definitions, &tokenize(input)?),
            Self::NoctisReminder(input) => {
                ensure!(
                    matches!(definitions, [when, message, mention]
                        if when.name == "when" && matches!(when.kind, LuaOptionKind::String)
                            && message.name == "message" && matches!(message.kind, LuaOptionKind::String)
                            && mention.name == "mention" && matches!(mention.kind, LuaOptionKind::Boolean)),
                    "unsupported reminder options"
                );
                let words = tokenize(input)?;
                let (seconds, message) = words.split_first().context("missing delay")?;
                let seconds = seconds.parse::<u64>()?;
                ensure!(
                    seconds > 0 && !message.is_empty(),
                    "expected seconds and a message"
                );
                let arguments = [format!("{seconds}s"), message.join(" "), "true".to_owned()];
                parse_options(definitions, &arguments)
            }
        }
    }
}

async fn resolve_route<'a>(
    scripts: &LuaEngine,
    root: &str,
    tail: &'a str,
) -> Option<(LuaCommandRoute, PrefixArguments<'a>)> {
    let leaf_end = tail.find(char::is_whitespace).unwrap_or(tail.len());
    let leaf = tail[..leaf_end].to_ascii_lowercase();
    if let Some(route) = scripts.command_route(root, Some(&leaf), true).await {
        let arguments = if route.definition().slash_group.is_some() {
            &tail[leaf_end..]
        } else {
            tail
        };
        return Some((route, PrefixArguments::Manifest(arguments)));
    }
    if let Some(route) = scripts.command_route(root, None, true).await {
        return Some((route, PrefixArguments::Manifest(tail)));
    }
    if root == "remindme" {
        let route = scripts.command_route("remind", None, true).await?;
        if route.module_id() == "scheduler" && route.definition().name == "remind" {
            return Some((route, PrefixArguments::NoctisReminder(tail)));
        }
    }
    None
}

pub(super) async fn guild_channel(
    http: &Http,
    guild: GuildId,
    id: ChannelId,
) -> Result<GuildChannel> {
    let channel = http
        .get_channel(id)
        .await?
        .guild()
        .ok_or_else(|| anyhow!("expected a server channel"))?;
    ensure!(
        channel.guild_id == guild,
        "channel belongs to a different server"
    );
    Ok(channel)
}

pub(super) async fn permission_channel(
    http: &Http,
    channel: &GuildChannel,
) -> Result<GuildChannel> {
    if matches!(
        channel.kind,
        ChannelType::NewsThread | ChannelType::PublicThread | ChannelType::PrivateThread
    ) {
        let parent = channel
            .parent_id
            .ok_or_else(|| anyhow!("thread parent is unavailable"))?;
        guild_channel(http, channel.guild_id, parent).await
    } else {
        Ok(channel.clone())
    }
}

pub(super) fn permissions(
    access: &DeliveryAccessContext,
    channel: &GuildChannel,
) -> (Permissions, Permissions) {
    (
        calculate_effective_channel_permissions(
            &access.guild,
            &access.actor_member.roles,
            access.actor_id,
            channel,
        ),
        calculate_effective_channel_permissions(
            &access.guild,
            &access.bot_member.roles,
            access.bot_user_id,
            channel,
        ),
    )
}

fn tokenize(input: &str) -> Result<Vec<String>> {
    let mut words = Vec::new();
    let mut chars = input.chars().peekable();
    while let Some(first) = chars.next() {
        if first.is_whitespace() {
            continue;
        }
        let mut word = String::new();
        if matches!(first, '"' | '\'') {
            loop {
                match chars.next() {
                    Some(ch) if ch == first => break,
                    Some('\\') => word.push(chars.next().ok_or_else(|| anyhow!("unclosed quote"))?),
                    Some(ch) => word.push(ch),
                    None => return Err(anyhow!("unclosed quote")),
                }
            }
            ensure!(
                chars.peek().is_none_or(|ch| ch.is_whitespace()),
                "expected a space after quote"
            );
        } else {
            word.push(first);
            while let Some(ch) = chars.next_if(|ch| !ch.is_whitespace()) {
                word.push(ch);
            }
        }
        words.push(word);
    }
    Ok(words)
}

fn parse_options(definitions: &[LuaCommandOption], words: &[String]) -> Result<Value> {
    if definitions.iter().any(|option| is_branch(option.kind)) {
        let (name, rest) = words
            .split_first()
            .ok_or_else(|| anyhow!("expected a subcommand"))?;
        let branch = definitions
            .iter()
            .find(|option| is_branch(option.kind) && option.name.eq_ignore_ascii_case(name))
            .ok_or_else(|| anyhow!("unknown subcommand"))?;
        return Ok(json!({ branch.name.clone(): parse_options(&branch.options, rest)? }));
    }

    let mut object = Map::new();
    let mut words = words;
    for (index, option) in definitions.iter().enumerate() {
        let Some((word, rest)) = words.split_first() else {
            ensure!(!option.required, "a required argument is missing");
            continue;
        };
        let value = if index + 1 == definitions.len()
            && matches!(option.kind, LuaOptionKind::String)
            && option.choices.is_empty()
            && !rest.is_empty()
        {
            let text = words.join(" ");
            words = &[];
            parse_value(option, &text)?
        } else {
            words = rest;
            parse_value(option, word)?
        };
        object.insert(option.name.clone(), value);
    }
    ensure!(words.is_empty(), "too many arguments");
    Ok(Value::Object(object))
}

fn is_branch(kind: LuaOptionKind) -> bool {
    matches!(
        kind,
        LuaOptionKind::Subcommand | LuaOptionKind::SubcommandGroup
    )
}

fn parse_value(option: &LuaCommandOption, word: &str) -> Result<Value> {
    let value = match option.kind {
        LuaOptionKind::String => {
            let len = word.chars().count();
            ensure!(
                len >= usize::from(option.min_length.unwrap_or(0))
                    && len <= usize::from(option.max_length.unwrap_or(6000)),
                "invalid text length"
            );
            json!(word)
        }
        LuaOptionKind::Integer => {
            let n = word.parse::<i64>()?;
            ensure!(
                (-(1_i64 << 53)..=(1_i64 << 53)).contains(&n),
                "integer is outside the Discord range"
            );
            json!(n)
        }
        LuaOptionKind::Number => {
            let n = word.parse::<f64>()?;
            ensure!(
                n.is_finite() && n.abs() <= (1_i64 << 53) as f64,
                "invalid number"
            );
            json!(n)
        }
        LuaOptionKind::Boolean => json!(word.parse::<bool>()?),
        LuaOptionKind::User => json!(identifier(word, &["<@!", "<@"])?),
        LuaOptionKind::Channel => json!(identifier(word, &["<#"])?),
        LuaOptionKind::Role => json!(identifier(word, &["<@&"])?),
        LuaOptionKind::Mentionable => json!(identifier(word, &["<@&", "<@!", "<@"])?),
        LuaOptionKind::Attachment => json!(identifier(word, &[])?),
        _ => return Err(anyhow!("unexpected option type")),
    };
    if let Some(number) = value.as_f64() {
        ensure!(
            option.min_value.is_none_or(|min| number >= min)
                && option.max_value.is_none_or(|max| number <= max),
            "number is outside the allowed range"
        );
    }
    ensure!(
        option.choices.is_empty()
            || option.choices.iter().any(|choice| choice.value == value
                || matches!(option.kind, LuaOptionKind::Number)
                    && choice.value.as_f64() == value.as_f64()),
        "invalid choice"
    );
    Ok(value)
}

fn identifier(input: &str, mention_prefixes: &[&str]) -> Result<String> {
    let id = mention_prefixes
        .iter()
        .find_map(|prefix| input.strip_prefix(prefix)?.strip_suffix('>'))
        .unwrap_or(input);
    ensure!(
        !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()),
        "invalid Discord ID"
    );
    Ok(executor::parse_snowflake(id)?.to_string())
}

async fn validate_ids(
    http: &Http,
    access: &DeliveryAccessContext,
    message: &Message,
    definitions: &[LuaCommandOption],
    options: &Value,
) -> Result<()> {
    let mut pending = vec![(definitions, options)];
    while let Some((definitions, options)) = pending.pop() {
        for option in definitions {
            let Some(value) = options.get(&option.name) else {
                continue;
            };
            if is_branch(option.kind) {
                pending.push((&option.options, value));
                continue;
            }
            let Some(id) = value
                .as_str()
                .and_then(|id| id.parse::<u64>().ok())
                .filter(|id| *id != 0)
            else {
                continue;
            };
            match option.kind {
                LuaOptionKind::User => {
                    access.guild_id.member(http, UserId::new(id)).await?;
                }
                LuaOptionKind::Role => ensure!(
                    access.guild.roles.contains_key(&RoleId::new(id)),
                    "role is unavailable"
                ),
                LuaOptionKind::Mentionable
                    if !access.guild.roles.contains_key(&RoleId::new(id)) =>
                {
                    access.guild_id.member(http, UserId::new(id)).await?;
                }
                LuaOptionKind::Channel => {
                    let channel = guild_channel(http, access.guild_id, ChannelId::new(id)).await?;
                    let target = permission_channel(http, &channel).await?;
                    let (actor, _) = permissions(access, &target);
                    ensure!(
                        actor.contains(Permissions::VIEW_CHANNEL),
                        "channel is not visible"
                    );
                    if channel.kind == ChannelType::PrivateThread
                        && !actor.contains(Permissions::MANAGE_THREADS)
                    {
                        channel
                            .id
                            .get_thread_member(http, access.actor_id, false)
                            .await?;
                    }
                }
                LuaOptionKind::Attachment => ensure!(
                    message
                        .attachments
                        .iter()
                        .any(|attachment| attachment.id.get() == id),
                    "attachment is not in this message"
                ),
                _ => {}
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn prefix_settings_are_opt_in_and_guild_scoped() {
        let storage = Storage::memory();
        assert!(!is_enabled(&storage, "42").await.unwrap());
        assert!(!is_enabled(&storage, "43").await.unwrap());
        set_enabled(&storage, "42", "44", true).await.unwrap();
        assert!(is_enabled(&storage, "42").await.unwrap());
        assert!(!is_enabled(&storage, "43").await.unwrap());
        set_enabled(&storage, "42", "44", false).await.unwrap();
        assert!(!is_enabled(&storage, "42").await.unwrap());
    }

    #[tokio::test]
    async fn bundled_reminder_resolves_and_emits_the_same_action_for_both_surfaces() {
        use crate::lua::{LuaAction, LuaExecutionContext, LuaLimits};

        let scripts = LuaEngine::load(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts"),
            LuaLimits {
                memory_bytes: 8 * 1024 * 1024,
                instruction_limit: 250_000,
                hook_granularity: 1000,
            },
        )
        .unwrap();
        let definitions = scripts.slash_command_definitions().await;
        assert!(definitions.len() <= crate::discord::commands::MAX_LUA_COMMANDS);
        let (prefix, arguments) = resolve_route(&scripts, "remindme", "90 check the oven")
            .await
            .unwrap();
        let slash = scripts.command_route("remind", None, false).await.unwrap();
        assert_eq!(prefix.module_id(), slash.module_id());
        assert_eq!(prefix.definition().name, slash.definition().name);

        let expected = json!({"when": "90s", "message": "check the oven", "mention": true});
        let parsed = arguments.parse(&prefix.definition().options).unwrap();
        assert_eq!(parsed, expected);
        assert!(
            PrefixArguments::NoctisReminder("0 test")
                .parse(&prefix.definition().options)
                .is_err()
        );
        assert!(
            PrefixArguments::NoctisReminder("90")
                .parse(&prefix.definition().options)
                .is_err()
        );
        let context = |options| LuaExecutionContext {
            guild_id: Some("42".to_owned()),
            channel_id: "43".to_owned(),
            user_id: "44".to_owned(),
            user_name: "test".to_owned(),
            member_roles: Vec::new(),
            member_permissions: "0".to_owned(),
            locale: "en".to_owned(),
            options,
            config: prefix.default_config(),
        };
        let prefix_actions = scripts
            .execute_routed_command(&prefix, context(parsed))
            .await
            .unwrap();
        let slash_actions = scripts
            .execute_routed_command(&slash, context(expected))
            .await
            .unwrap();
        assert!(matches!(
            prefix_actions.as_slice(),
            [LuaAction::Scheduler { .. }]
        ));
        assert_eq!(
            serde_json::to_value(prefix_actions).unwrap(),
            serde_json::to_value(slash_actions).unwrap(),
        );
    }

    #[test]
    fn parses_nested_prefix_options_and_keeps_discord_ids_as_strings() {
        let definitions = serde_json::from_value::<Vec<LuaCommandOption>>(json!([
            { "type": "subcommand_group", "name": "staff", "description": "Staff", "options": [
                { "type": "subcommand", "name": "note", "description": "Note", "options": [
                    { "type": "user", "name": "user", "description": "User", "required": true },
                    { "type": "string", "name": "text", "description": "Text", "required": true }
                ]}
            ]}
        ]))
        .unwrap();
        let words = tokenize(r#"staff note <@42> "hello there""#).unwrap();
        assert_eq!(
            parse_options(&definitions, &words).unwrap(),
            json!({"staff": {"note": {"user": "42", "text": "hello there"}}})
        );
        assert!(parse_options(&definitions, &tokenize("staff note <#42> text").unwrap()).is_err());
        assert!(parse_options(&definitions, &tokenize("staff other").unwrap()).is_err());
        assert!(tokenize(r#"staff note "unclosed"#).is_err());
    }
}
