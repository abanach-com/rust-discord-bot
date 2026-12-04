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
        LuaAction, LuaCommandOption, LuaCommandRoute, LuaEngine, LuaInstallationContext,
        LuaInteractionContext, LuaOptionKind,
    },
    storage::{Storage, UpdateModuleSettingsParams},
};

use super::{
    commands::HOST_COMMAND_NAMES,
    custom_commands,
    executor::{self, ActionOrigin, CommandDelivery},
    handler::{LuaCommandResult, LuaInvocation, command_denial, invoke_lua_command},
    operator,
    scheduler::{DeliveryAccessContext, calculate_effective_channel_permissions},
};

pub(super) const SETTINGS_ID: &str = "host.command_router";
const BANK_ALIASES: &[&str] = &["deposit", "withdraw"];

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
    custom_pool: Option<&sqlx::PgPool>,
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
    if !valid_prefix_name(&root) {
        return Ok(());
    }

    let tail = input[root_end..].trim_start();
    let reload = operator::RELOAD_NAMES.contains(&root.as_str());
    let resolved = if reload {
        None
    } else {
        resolve_route(&state.scripts, &root, tail).await
    };
    if let Some((route, _)) = &resolved {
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
    } else if !reload
        && (custom_pool.is_none()
            || HOST_COMMAND_NAMES.contains(&root.as_str())
            || BANK_ALIASES.contains(&root.as_str())
            || matches!(root.as_str(), "remindme" | "reptop" | "claim" | "close")
            || state.scripts.is_prefix_reserved(&root).await)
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

    let custom_response = match (&resolved, custom_pool) {
        (None, Some(pool)) if !reload => {
            let Some(response) = custom_commands::exact_response(pool, &guild_id, &root).await?
            else {
                return Ok(());
            };
            Some(response)
        }
        _ => None,
    };
    let access = DeliveryAccessContext::fetch(&ctx.http, guild, message.author.id).await?;
    let channel = guild_channel(&ctx.http, guild, message.channel_id).await?;
    let parent = permission_channel(&ctx.http, &channel).await?;
    let (actor_permissions, app_permissions) = permissions(&access, &parent);
    if !actor_permissions
        .contains(Permissions::VIEW_CHANNEL | Permissions::USE_APPLICATION_COMMANDS)
        || !app_permissions.contains(Permissions::VIEW_CHANNEL)
        || (resolved
            .as_ref()
            .is_some_and(|(route, _)| route.definition().nsfw)
            && !parent.nsfw)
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
    if reload {
        return operator::reload_scripts(ctx, state, &origin, &delivery, locale, tail).await;
    }
    let Some((route, arguments)) = resolved else {
        let Some(content) = custom_response else {
            return Ok(());
        };
        if let Some(reason) =
            command_denial(ctx, state, &origin, "custom_commands", &root, locale).await
        {
            return delivery.reply(ctx, &reason, true).await;
        }
        let action = LuaAction::SendMessage {
            channel_id: None,
            content,
        };
        action.validate().map_err(anyhow::Error::msg)?;
        return executor::run_command_actions(
            ctx,
            state,
            &delivery,
            "custom_commands",
            &origin,
            &[action],
            None,
        )
        .await;
    };
    let definition = route.definition();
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

fn valid_prefix_name(name: &str) -> bool {
    (1..=32).contains(&name.len())
        && name.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

enum PrefixArguments<'a> {
    Manifest(&'a str),
    Bank(&'static str, &'a str),
    ReputationRanking(&'a str),
    NoctisReminder(&'a str),
    NoctisTrade(&'a str),
    NoctisMarket(&'a str),
    NoctisPlanner(&'a str),
    PoeWatchlist(&'a str),
    TicketSubject(&'a str),
    TicketBranch(&'static str, &'a str),
    ModmailReply(&'a str),
}

impl PrefixArguments<'_> {
    fn parse(self, definitions: &[LuaCommandOption]) -> Result<Value> {
        match self {
            Self::Manifest(input) => parse_options(definitions, &tokenize(input)?),
            Self::Bank(branch, input) => {
                let definition = require_branch(definitions, branch)?;
                let amount = input.trim();
                let options = if amount.eq_ignore_ascii_case("all") {
                    named_options(&definition.options, [])?
                } else {
                    ensure!(
                        !amount.is_empty() && amount.bytes().all(|byte| byte.is_ascii_digit()),
                        "expected an integer amount or all"
                    );
                    named_options(&definition.options, [("amount", amount)])?
                };
                Ok(json!({ (branch): options }))
            }
            Self::ReputationRanking(input) => {
                ensure!(input.trim().is_empty(), "reptop takes no arguments");
                named_options(definitions, [("metric", "reputation")])
            }
            Self::NoctisTrade(input) => {
                if let Some((item, price)) = input.split_once('|') {
                    return named_options(
                        definitions,
                        [("item", item.trim()), ("price", price.trim())],
                    );
                }
                let words = tokenize(input)?;
                let [game, item, price] = words.as_slice() else {
                    anyhow::bail!("expected an item and price separated by |");
                };
                named_options(
                    definitions,
                    [
                        ("game", game.to_ascii_lowercase().as_str()),
                        ("item", item.as_str()),
                        ("price", price.as_str()),
                    ],
                )
            }
            Self::NoctisMarket(input) => {
                let words = tokenize(input)?;
                let (game, item) = match words.split_first() {
                    Some((game, rest)) if is_poe_game(game) => {
                        (Some(game.to_ascii_lowercase()), rest)
                    }
                    _ => (None, words.as_slice()),
                };
                let item = item.join(" ");
                let options = named_options(
                    definitions,
                    [
                        game.as_deref().map(|value| ("game", value)),
                        (!item.is_empty()).then_some(("item", item.as_str())),
                    ]
                    .into_iter()
                    .flatten(),
                )?;
                Ok(options)
            }
            Self::PoeWatchlist(input) => parse_watchlist(definitions, input),
            Self::NoctisPlanner(input) => {
                let words = tokenize(input)?;
                let game = match words.as_slice() {
                    [] => None,
                    [word] if word.eq_ignore_ascii_case("list") => None,
                    [verb, version] if verb.eq_ignore_ascii_case("list") => {
                        let game =
                            crate::integrations::providers::gaming_hub::PoeGame::parse(version)
                                .map_err(anyhow::Error::msg)?;
                        Some(game.namespace())
                    }
                    _ => anyhow::bail!("expected !pob list [poe1|poe2]"),
                };
                named_options(definitions, game.map(|value| ("game", value)))
            }
            Self::TicketSubject(input) => {
                let subject = tokenize(input)?.join(" ");
                let subject = if subject.is_empty() {
                    "Support ticket"
                } else {
                    &subject
                };
                let short = subject.chars().take(100).collect::<String>();
                let branch = require_branch(definitions, "open")?;
                Ok(json!({ "open": named_options(&branch.options, [
                    ("subject", short.as_str()), ("description", subject),
                ])? }))
            }
            Self::TicketBranch(branch, input) => {
                let definition = require_branch(definitions, branch)?;
                Ok(json!({ (branch): parse_options(&definition.options, &tokenize(input)?)? }))
            }
            Self::ModmailReply(input) => {
                let words = tokenize(input)?;
                // Legacy SQL case IDs have no safe implicit mapping to the active thread.
                ensure!(
                    !words
                        .first()
                        .is_some_and(|word| executor::parse_snowflake(word).is_ok()),
                    "use the slash command inside the current Modmail case"
                );
                parse_options(definitions, &words)
            }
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

fn parse_watchlist(definitions: &[LuaCommandOption], input: &str) -> Result<Value> {
    let words = tokenize(input)?;
    let (operation, rest) = match words.split_first() {
        Some((operation, rest)) => (operation.to_ascii_lowercase(), rest),
        None => ("list".to_owned(), &[][..]),
    };
    let (game, rest) = match rest.split_first() {
        Some((game, rest)) if is_poe_game(game) => (Some(game.to_ascii_lowercase()), rest),
        _ => (None, rest),
    };
    let mut options = vec![("operation", operation.as_str())];
    options.extend(game.as_deref().map(|value| ("game", value)));
    match (operation.as_str(), rest) {
        ("list", []) => {}
        ("set", [item, direction, threshold, league @ ..]) if league.len() <= 1 => {
            options.extend([
                ("item", item.as_str()),
                ("direction", direction.as_str()),
                ("threshold", threshold.as_str()),
            ]);
            options.extend(league.first().map(|value| ("league", value.as_str())));
        }
        ("remove", [item, league @ ..]) if league.len() <= 1 => {
            options.push(("item", item));
            options.extend(league.first().map(|value| ("league", value.as_str())));
        }
        _ => anyhow::bail!("invalid price watch arguments"),
    }
    named_options(definitions, options)
}

fn is_poe_game(value: &str) -> bool {
    value.eq_ignore_ascii_case("poe1") || value.eq_ignore_ascii_case("poe2")
}

fn named_options<'a>(
    definitions: &[LuaCommandOption],
    inputs: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Result<Value> {
    let mut options = Map::new();
    for (name, value) in inputs {
        let option = definitions
            .iter()
            .find(|option| option.name == name)
            .context("legacy argument has no matching command option")?;
        options.insert(name.to_owned(), parse_value(option, value)?);
    }
    ensure!(
        definitions
            .iter()
            .all(|option| !option.required || options.contains_key(&option.name)),
        "a required argument is missing"
    );
    Ok(Value::Object(options))
}

fn require_branch<'a>(
    definitions: &'a [LuaCommandOption],
    name: &str,
) -> Result<&'a LuaCommandOption> {
    definitions
        .iter()
        .find(|option| option.name == name && matches!(option.kind, LuaOptionKind::Subcommand))
        .context("legacy operation has no matching subcommand")
}

fn prefix_arguments<'a>(
    route: &LuaCommandRoute,
    root: &str,
    leaf: &str,
    input: &'a str,
) -> PrefixArguments<'a> {
    match (route.module_id(), root, leaf) {
        ("poe_economy", "wts" | "wtb", _) => PrefixArguments::NoctisTrade(input),
        ("poe_economy", "price" | "trend" | "league", _) => PrefixArguments::NoctisMarket(input),
        ("poe_economy", "pob", _) => PrefixArguments::NoctisPlanner(input),
        ("poe_economy", "watchlist", _) | ("poe_economy", "poe", "watchlist") => {
            PrefixArguments::PoeWatchlist(input)
        }
        ("modmail", "modmail", "reply") => PrefixArguments::ModmailReply(input),
        ("tickets", "ticket", leaf)
            if require_branch(&route.definition().options, leaf).is_err() =>
        {
            PrefixArguments::TicketSubject(input)
        }
        _ => PrefixArguments::Manifest(input),
    }
}

async fn resolve_route<'a>(
    scripts: &LuaEngine,
    root: &str,
    tail: &'a str,
) -> Option<(LuaCommandRoute, PrefixArguments<'a>)> {
    // The slash name /links remains registered to server_info.
    if root == "links"
        && let Some(route) = scripts.command_route("poe", Some("links"), true).await
        && route.module_id() == "memberlinks"
    {
        return Some((route, PrefixArguments::Manifest(tail)));
    }
    let leaf_end = tail.find(char::is_whitespace).unwrap_or(tail.len());
    let leaf = tail[..leaf_end].to_ascii_lowercase();
    if let Some(route) = scripts.command_route(root, Some(&leaf), true).await {
        let arguments = if route.definition().slash_group.is_some() {
            &tail[leaf_end..]
        } else {
            tail
        };
        let arguments = prefix_arguments(&route, root, &leaf, arguments);
        return Some((route, arguments));
    }
    if let Some(route) = scripts.command_route(root, None, true).await {
        let arguments = prefix_arguments(&route, root, &leaf, tail);
        return Some((route, arguments));
    }
    if let Some(&branch) = BANK_ALIASES.iter().find(|&&branch| branch == root) {
        let route = scripts.command_route("bank", None, true).await?;
        if route.module_id() == "progression"
            && route.definition().name == "bank"
            && require_branch(&route.definition().options, branch).is_ok()
        {
            return Some((route, PrefixArguments::Bank(branch, tail)));
        }
    }
    if root == "reptop"
        && let Some(route) = scripts.command_route("leaderboard", None, true).await
        && route.module_id() == "progression"
        && route.definition().name == "leaderboard"
    {
        return Some((route, PrefixArguments::ReputationRanking(tail)));
    }
    if let Some(branch) = match root {
        "claim" => Some("claim"),
        "close" => Some("close"),
        _ => None,
    } {
        let route = scripts.command_route("ticket", None, true).await?;
        if route.module_id() == "tickets"
            && require_branch(&route.definition().options, branch).is_ok()
        {
            return Some((route, PrefixArguments::TicketBranch(branch, tail)));
        }
    }
    if root == "help" {
        let route = scripts.command_route("legacy", Some("help"), true).await?;
        if route.module_id() == "noctis_compat" && route.definition().name == "legacy_help" {
            return Some((route, PrefixArguments::Manifest(tail)));
        }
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
mod bank_tests;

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
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts"),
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

    #[tokio::test]
    async fn installed_noctis_aliases_reach_the_same_lua_effect_as_slash() {
        use crate::lua::{LuaExecutionContext, LuaLimits};

        let engine = LuaEngine::load(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts"),
            LuaLimits {
                memory_bytes: 8 * 1024 * 1024,
                instruction_limit: 250_000,
                hook_granularity: 1000,
            },
        )
        .unwrap();
        let roots = engine.slash_command_definitions().await;
        assert!(roots.len() <= crate::discord::commands::MAX_LUA_COMMANDS);
        assert!(roots.iter().all(|root| root.options.len() <= 25));
        assert!(engine.is_prefix_reserved("poe").await);
        assert!(engine.is_prefix_reserved("wts").await);

        for (root, leaf, alias, args, expected_options, expected_effect) in [
            (
                "legacy",
                "help",
                "help",
                "2",
                json!({"selection": "2"}),
                "noctis_catalog",
            ),
            (
                "legacy",
                "scripts",
                "scripts",
                "",
                json!({}),
                "noctis_catalog",
            ),
            (
                "legacy",
                "echo",
                "echo",
                "hello world",
                json!({"text": "hello world"}),
                "reply",
            ),
            ("legacy", "whoami", "whoami", "", json!({}), "reply"),
            (
                "poe",
                "wts",
                "wts",
                "Sample Orb | 2 chaos",
                json!({"item": "Sample Orb", "price": "2 chaos"}),
                "send_message",
            ),
            (
                "poe",
                "wtb",
                "wtb",
                "poe2 \"Sample Orb\" \"2 chaos\"",
                json!({"item": "Sample Orb", "price": "2 chaos", "game": "poe2"}),
                "send_message",
            ),
            (
                "poe",
                "price",
                "price",
                "poe2 divine orb",
                json!({"game": "poe2", "item": "divine orb"}),
                "poe_read",
            ),
            (
                "poe",
                "trend",
                "trend",
                "divine",
                json!({"item": "divine"}),
                "poe_read",
            ),
            (
                "poe",
                "league",
                "league",
                "poe1",
                json!({"game": "poe1"}),
                "poe_read",
            ),
            (
                "poe",
                "pob",
                "pob",
                "list poe2",
                json!({"game": "poe2"}),
                "poe_read",
            ),
            ("poe", "help", "poeinfo", "", json!({}), "reply"),
            (
                "voice",
                "name",
                "voice",
                "name My test room",
                json!({"name": "My test room"}),
                "temp_voice",
            ),
            (
                "voice",
                "limit",
                "voice",
                "limit 12",
                json!({"limit": 12}),
                "temp_voice",
            ),
            (
                "modmail",
                "setup",
                "modmail",
                "setup <#44>",
                json!({"channel": "44"}),
                "modmail",
            ),
            (
                "modmail",
                "reply",
                "modmail",
                "reply Synthetic reply",
                json!({"message": "Synthetic reply"}),
                "modmail",
            ),
            ("modmail", "close", "modmail", "close", json!({}), "modmail"),
        ] {
            let (prefix, arguments) = resolve_route(&engine, alias, args).await.unwrap();
            let slash = engine.command_route(root, Some(leaf), false).await.unwrap();
            assert_eq!(prefix.module_id(), slash.module_id());
            assert_eq!(prefix.definition().name, slash.definition().name);
            if root == "modmail" {
                assert_eq!(
                    slash.definition().default_member_permissions.as_deref(),
                    Some("8")
                );
            }
            let parsed = arguments.parse(&prefix.definition().options).unwrap();
            assert_eq!(parsed, expected_options);
            let invoke = |options| LuaExecutionContext {
                guild_id: Some("42".to_owned()),
                channel_id: "43".to_owned(),
                user_id: "44".to_owned(),
                user_name: "test".to_owned(),
                member_roles: Vec::new(),
                member_permissions: "8".to_owned(),
                locale: "en".to_owned(),
                options,
                config: prefix.default_config(),
            };
            if (root, leaf) == ("poe", "pob") {
                for (options, expected_game) in
                    [(json!({}), "poe2"), (json!({"game": "poe1"}), "poe1")]
                {
                    let mut context = invoke(options);
                    context.config = json!({"default_game": "poe2"});
                    let actions = engine
                        .execute_routed_command(&slash, context)
                        .await
                        .unwrap();
                    assert_eq!(
                        serde_json::to_value(actions).unwrap()[0]["game"],
                        expected_game
                    );
                }
            }
            let prefix_actions = engine
                .execute_routed_command(&prefix, invoke(parsed))
                .await
                .unwrap();
            let slash_actions = engine
                .execute_routed_command(&slash, invoke(expected_options))
                .await
                .unwrap();
            assert_eq!(prefix_actions.len(), 1);
            assert_eq!(prefix_actions[0].policy_action_key(), expected_effect);
            assert_eq!(
                serde_json::to_value(prefix_actions).unwrap(),
                serde_json::to_value(slash_actions).unwrap()
            );
        }

        for (root, args) in [
            ("voice", "limit 100"),
            ("wts", "Sample Orb |"),
            ("modmail", "reply 123 legacy case"),
            ("trend", "poe2"),
            ("pob", "note 12 text"),
        ] {
            let (route, args) = resolve_route(&engine, root, args).await.unwrap();
            assert!(args.parse(&route.definition().options).is_err());
        }

        for (root, args, expected) in [
            (
                "ticket",
                "",
                json!({"open": {"subject": "Support ticket", "description": "Support ticket"}}),
            ),
            (
                "ticket",
                "My issue",
                json!({"open": {"subject": "My issue", "description": "My issue"}}),
            ),
            ("claim", "", json!({"claim": {}})),
            ("close", "", json!({"close": {}})),
        ] {
            let (route, args) = resolve_route(&engine, root, args).await.unwrap();
            assert_eq!(route.module_id(), "tickets");
            assert_eq!(route.definition().name, "ticket");
            assert_eq!(args.parse(&route.definition().options).unwrap(), expected);
        }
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
