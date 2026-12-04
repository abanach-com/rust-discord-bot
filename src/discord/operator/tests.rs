use std::{path::Path, sync::Arc, time::Duration};

use axum::{
    Json, Router,
    extract::{State, WebSocketUpgrade, ws::Message as SocketMessage},
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};
use serenity::all::{
    Context, EventHandler, GatewayIntents, GuildCreateEvent, HttpBuilder, Message, Permissions,
    Ready,
};
use tokio::sync::{Mutex, oneshot};

use super::{RELOAD_COMMAND, SETTINGS_ID};
use crate::{
    AppState,
    config::Config,
    discord::{Handler, prefix},
    policy::{CommandPolicyRule, PolicyEffect, PolicyResource},
    rate_limit::RateLimitQuota,
};

const GUILD: &str = "110";
const OTHER_GUILD: &str = "120";
const CHANNEL: &str = "210";
const OTHER_CHANNEL: &str = "220";
const BOT: &str = "310";
const APP_OWNER: &str = "320";
const GUILD_OWNER: &str = "330";
const DM_CHANNEL: &str = "410";

fn user(id: &str) -> Value {
    json!({"id": id, "username": "Fixture", "discriminator": "0000", "bot": id == BOT})
}

fn channel(guild: &str, id: &str) -> Value {
    json!({"id": id, "guild_id": guild, "type": 0, "name": "Fixture", "permission_overwrites": []})
}

fn guild(guild: &str, channel_id: &str) -> Value {
    let permissions = Permissions::VIEW_CHANNEL | Permissions::USE_APPLICATION_COMMANDS;
    json!({
        "id": guild, "name": "Fixture", "owner_id": GUILD_OWNER, "afk_timeout": 300,
        "roles": [{"id": guild, "name": "@everyone", "color": 0, "colors": {"primary_color": 0}, "hoist": false,
            "position": 0, "permissions": permissions.bits().to_string(), "managed": false, "mentionable": false}],
        "emojis": [], "stickers": [], "features": [], "verification_level": 0, "mfa_level": 0,
        "default_message_notifications": 0, "explicit_content_filter": 0, "system_channel_flags": 0,
        "preferred_locale": "en-US", "nsfw_level": 0, "premium_tier": 0,
        "premium_progress_bar_enabled": false, "large": false, "unavailable": false, "member_count": 3,
        "joined_at": "2026-01-01T00:00:00Z", "threads": [], "presences": [], "voice_states": [],
        "stage_instances": [], "guild_scheduled_events": [], "members": [], "channels": [channel(guild, channel_id)]
    })
}

fn message(channel_id: &str, sender: &str, content: &str) -> Value {
    json!({
        "id": "510", "channel_id": channel_id, "author": user(sender), "content": content,
        "timestamp": "2026-01-01T00:00:00Z", "tts": false, "mention_everyone": false,
        "mentions": [], "mention_roles": [], "attachments": [], "embeds": [], "pinned": false, "type": 0
    })
}

#[derive(Clone)]
struct Discord {
    address: std::net::SocketAddr,
    direct_messages: Arc<Mutex<Vec<Value>>>,
    application: Arc<Mutex<Value>>,
}

async fn rest(
    State(discord): State<Discord>,
    method: Method,
    uri: Uri,
    body: axum::body::Bytes,
) -> Response {
    let path = uri.path().trim_start_matches("/api/v10");
    let payload = match (method, path) {
        (Method::GET, "/gateway" | "/gateway/bot") => json!({
            "url": format!("ws://{}/gateway/ws", discord.address), "shards": 1,
            "session_start_limit": {"total": 10, "remaining": 10, "reset_after": 1000, "max_concurrency": 1}
        }),
        (Method::GET, "/oauth2/applications/@me") => discord.application.lock().await.clone(),
        (Method::GET, "/users/@me") => user(BOT),
        (Method::GET, "/guilds/110") => guild(GUILD, CHANNEL),
        (Method::GET, "/guilds/120") => guild(OTHER_GUILD, OTHER_CHANNEL),
        (Method::GET, "/channels/210") => channel(GUILD, CHANNEL),
        (Method::GET, "/channels/220") => channel(OTHER_GUILD, OTHER_CHANNEL),
        (Method::GET, member) if member.starts_with("/guilds/") && member.contains("/members/") => {
            let id = member.rsplit('/').next().unwrap();
            assert!([BOT, APP_OWNER, GUILD_OWNER].contains(&id));
            json!({"user": user(id), "roles": [], "joined_at": "2026-01-01T00:00:00Z",
                "deaf": false, "mute": false, "flags": 0, "pending": false})
        }
        (Method::POST, "/users/@me/channels") => {
            let request: Value = serde_json::from_slice(&body).unwrap();
            let recipient = request["recipient_id"].as_str().unwrap();
            json!({"id": DM_CHANNEL, "type": 1, "recipients": [user(recipient)]})
        }
        (Method::POST, "/channels/410/messages") => {
            let request: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(request["allowed_mentions"]["parse"], json!([]));
            discord.direct_messages.lock().await.push(request.clone());
            message(DM_CHANNEL, BOT, request["content"].as_str().unwrap())
        }
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    Json(payload).into_response()
}

async fn gateway(ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(|mut socket| async move {
        socket
            .send(SocketMessage::Text(
                json!({
                    "op": 10, "d": {"heartbeat_interval": 45000}
                })
                .to_string()
                .into(),
            ))
            .await
            .unwrap();
        while let Some(Ok(SocketMessage::Text(text))) = socket.recv().await {
            let payload: Value = serde_json::from_str(text.as_str()).unwrap();
            if payload["op"] == 2 {
                socket
                    .send(SocketMessage::Text(
                        json!({
                            "op": 0, "s": 1, "t": "READY", "d": {
                                "v": 10, "user": user(BOT), "guilds": [], "session_id": "fixture",
                                "resume_gateway_url": "ws://127.0.0.1",
                                "application": {"id": BOT, "flags": 0}
                            }
                        })
                        .to_string()
                        .into(),
                    ))
                    .await
                    .unwrap();
                break;
            }
        }
        while let Some(Ok(_)) = socket.recv().await {}
    })
}

struct CaptureContext(Mutex<Option<oneshot::Sender<Context>>>);

#[serenity::async_trait]
impl EventHandler for CaptureContext {
    async fn ready(&self, ctx: Context, _: Ready) {
        self.0.lock().await.take().unwrap().send(ctx).unwrap();
    }
}

async fn bootstrap(scripts_dir: &Path) -> AppState {
    let address = "127.0.0.1:0".parse().unwrap();
    AppState::bootstrap(Config {
        discord_token: String::new(),
        discord_application_id: BOT.parse().unwrap(),
        discord_client_id: BOT.into(),
        discord_client_secret: String::new(),
        discord_oauth_redirect_url: "http://127.0.0.1/auth/discord/callback".into(),
        discord_dev_guild_id: None,
        dashboard_bind: address,
        dashboard_public_url: format!("http://{address}"),
        database_url: None,
        scripts_dir: scripts_dir.to_owned(),
        session_cookie_secure: false,
        session_ttl_seconds: 3600,
        lua_memory_limit_bytes: 4 * 1024 * 1024,
        lua_instruction_limit: 200_000,
        lua_hook_granularity: 100,
        lua_max_parallel: 8,
        lua_max_per_guild: 4,
        lua_command_timeout_ms: 3000,
        music_allowed_hosts: Default::default(),
        trusted_proxies: Default::default(),
        offline_mode: true,
        discord_api_base_url: "http://127.0.0.1".into(),
        transcript_encryption_key: None,
        transcript_active_key_id: "v1".into(),
        transcript_keyring: None,
        ticket_transcripts_disabled: true,
        integration_credential_key: None,
        integration_credential_active_key_id: "v1".into(),
        integration_credential_keyring: None,
        integration_credentials_disabled: true,
        metrics_token: None,
        metrics_allowed_ips: Default::default(),
    })
    .await
    .unwrap()
}

fn write_script(path: &Path, command: &str, reply: &str) {
    std::fs::write(path, format!(r#"
        return {{
            manifest = {{
                id = "fixture", name = "Fixture", version = "1.0.0",
                description = "Fixture module", category = "utility",
                commands = {{{{name = "{command}", description = "Read fixture"}}}}
            }},
            on_command = function() return {{{{type = "reply", content = "{reply}", ephemeral = true}}}} end
        }}
    "#)).unwrap();
}

async fn dispatch(handler: &Handler, ctx: &Context, sender: &str, guild_id: &str, content: &str) {
    let channel_id = if guild_id == GUILD {
        CHANNEL
    } else {
        OTHER_CHANNEL
    };
    let mut event = message(channel_id, sender, content);
    event["guild_id"] = json!(guild_id);
    handler
        .message(
            ctx.clone(),
            serde_json::from_value::<Message>(event).unwrap(),
        )
        .await;
}

#[tokio::test]
async fn discord_reload_aliases_enforce_guild_policy_and_application_ownership() {
    let scripts = tempfile::tempdir().unwrap();
    let source = scripts.path().join("fixture.lua");
    write_script(&source, "fixture", "original");
    let state = bootstrap(scripts.path()).await;
    let handler = Handler::new(state.clone());

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let discord = Discord {
        address: listener.local_addr().unwrap(),
        direct_messages: Default::default(),
        application: Arc::new(Mutex::new(json!({
            "id": BOT, "name": "Fixture", "description": "", "bot_public": false,
            "bot_require_code_grant": false, "verify_key": "", "owner": user(APP_OWNER)
        }))),
    };
    let router = Router::new()
        .route("/gateway/ws", get(gateway))
        .fallback(rest)
        .with_state(discord.clone());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let http = HttpBuilder::new("mock-token")
        .proxy(format!("http://{}", discord.address))
        .ratelimiter_disabled(true)
        .build();
    let (ready_tx, ready_rx) = oneshot::channel();
    let mut client = serenity::client::ClientBuilder::new_with_http(http, GatewayIntents::all())
        .event_handler(CaptureContext(Mutex::new(Some(ready_tx))))
        .await
        .unwrap();
    let manager = client.shard_manager.clone();
    let client = tokio::spawn(async move { client.start().await.unwrap() });
    let ctx = tokio::time::timeout(Duration::from_secs(10), ready_rx)
        .await
        .unwrap()
        .unwrap();
    for (id, channel) in [(GUILD, CHANNEL), (OTHER_GUILD, OTHER_CHANNEL)] {
        ctx.cache
            .update(&mut serde_json::from_value::<GuildCreateEvent>(guild(id, channel)).unwrap());
    }

    write_script(&source, "fixture", "updated");
    dispatch(&handler, &ctx, APP_OWNER, GUILD, "!reloadscripts").await;
    prefix::set_enabled(&state.storage, GUILD, GUILD_OWNER, true)
        .await
        .unwrap();
    dispatch(&handler, &ctx, APP_OWNER, OTHER_GUILD, "!reloadlua").await;
    assert!(discord.direct_messages.lock().await.is_empty());

    dispatch(&handler, &ctx, GUILD_OWNER, GUILD, "!reloadscripts").await;
    dispatch(
        &handler,
        &ctx,
        APP_OWNER,
        GUILD,
        "!reloadscripts fixture.lua",
    )
    .await;
    dispatch(&handler, &ctx, APP_OWNER, GUILD, "!fixture").await;
    assert!(
        state
            .storage
            .list_audit_events(GUILD, 30)
            .await
            .unwrap()
            .iter()
            .all(|e| !e.event.starts_with("lua_reload"))
    );

    dispatch(&handler, &ctx, APP_OWNER, GUILD, "!reloadscripts").await;
    dispatch(&handler, &ctx, APP_OWNER, GUILD, "!fixture").await;

    {
        let mut application = discord.application.lock().await;
        application["owner"] = Value::Null;
        application["team"] =
            json!({"id": "610", "name": "Fixture", "members": [], "owner_user_id": APP_OWNER});
    }
    write_script(&source, "fixture", "team update");
    dispatch(&handler, &ctx, APP_OWNER, GUILD, "!reloadlua").await;
    dispatch(&handler, &ctx, APP_OWNER, GUILD, "!fixture").await;

    std::fs::write(&source, "invalid Lua !!!").unwrap();
    dispatch(&handler, &ctx, APP_OWNER, GUILD, "!reloadlua").await;
    write_script(&source, "renamed", "unregistered");
    dispatch(&handler, &ctx, APP_OWNER, GUILD, "!reloadscripts").await;
    dispatch(&handler, &ctx, APP_OWNER, GUILD, "!fixture").await;

    let rule = CommandPolicyRule::new_guild_rule(
        GUILD.into(),
        PolicyResource::Command {
            module_id: SETTINGS_ID.into(),
            command_name: RELOAD_COMMAND.into(),
        },
        PolicyEffect::Deny,
        0,
        GUILD_OWNER.into(),
    )
    .unwrap();
    state
        .storage
        .upsert_policy_rule(rule, Some(GUILD_OWNER))
        .await
        .unwrap();
    write_script(&source, "fixture", "must not activate");
    for name in ["!reloadlua", "!reloadscripts"] {
        dispatch(&handler, &ctx, APP_OWNER, GUILD, name).await;
    }
    state
        .rate_limiter
        .set_quota("cmd:reloadscripts", RateLimitQuota::new(1, 60));
    dispatch(&handler, &ctx, APP_OWNER, GUILD, "!reloadlua").await;
    dispatch(&handler, &ctx, APP_OWNER, GUILD, "!fixture").await;

    let replies = discord.direct_messages.lock().await;
    let contents: Vec<_> = replies
        .iter()
        .map(|message| message["content"].as_str().unwrap())
        .collect();
    assert_eq!(
        &contents[..10],
        [
            "Only the Discord application owner can reload scripts.",
            "Usage: !reloadscripts",
            "original",
            "Reloaded 1 Lua modules.",
            "updated",
            "Reloaded 1 Lua modules.",
            "team update",
            "Lua reload failed. The active scripts are still in use.",
            "Command declarations changed. Restart the bot to reload and register commands.",
            "team update",
        ]
    );
    assert!(
        contents[10].starts_with("Denied by policy rule"),
        "{contents:?}"
    );
    assert_eq!(contents[10], contents[11]);
    assert!(contents[12].contains("reloadscripts"), "{contents:?}");
    assert_eq!(&contents[13..], ["team update"]);

    let audits = state.storage.list_audit_events(GUILD, 30).await.unwrap();
    let reload_audits: Vec<_> = audits
        .iter()
        .filter(|e| e.event.starts_with("lua_reload"))
        .collect();
    assert_eq!(reload_audits.len(), 8);
    assert!(
        reload_audits
            .iter()
            .all(|e| e.actor_id.as_deref() == Some(APP_OWNER) && e.module_id == SETTINGS_ID)
    );
    assert!(
        state
            .storage
            .list_audit_events(OTHER_GUILD, 30)
            .await
            .unwrap()
            .is_empty()
    );

    manager.shutdown_all().await;
    client.await.unwrap();
    server.abort();
}
