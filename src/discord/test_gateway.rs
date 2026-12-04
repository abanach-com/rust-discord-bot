use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::Arc,
    time::Duration,
};

use axum::{
    Json, Router,
    extract::{State, WebSocketUpgrade, ws::Message as SocketMessage},
    http::{HeaderMap, Method, StatusCode, Uri, header::CONTENT_TYPE},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};
use serenity::all::{
    Context, EventHandler, GatewayIntents, GuildCreateEvent, HttpBuilder, Interaction, Message,
    Permissions, Ready,
};
use tokio::sync::{Mutex, Notify, oneshot};

use crate::{AppState, config::Config, discord::Handler};

pub(super) const GUILD: &str = "110";
pub(super) const OTHER_GUILD: &str = "120";
pub(super) const CHANNEL: &str = "210";
pub(super) const OTHER_CHANNEL: &str = "220";
const BOT: &str = "310";
pub(super) const APP_OWNER: &str = "320";
pub(super) const GUILD_OWNER: &str = "330";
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

pub(super) fn message(channel_id: &str, sender: &str, content: &str) -> Value {
    json!({
        "id": "510", "channel_id": channel_id, "author": user(sender), "content": content,
        "timestamp": "2026-01-01T00:00:00Z", "tts": false, "mention_everyone": false,
        "mentions": [], "mention_roles": [], "attachments": [], "embeds": [], "pinned": false, "type": 0
    })
}

pub(super) struct GuildUpload {
    pub(super) channel_id: String,
    pub(super) content_type: String,
    pub(super) body: axum::body::Bytes,
}

#[derive(Clone)]
pub(super) struct Discord {
    address: std::net::SocketAddr,
    pub(super) direct_messages: Arc<Mutex<Vec<Value>>>,
    pub(super) application: Arc<Mutex<Value>>,
    pub(super) interaction_messages: Arc<Mutex<Vec<Value>>>,
    acknowledgements: Arc<Mutex<HashSet<String>>>,
    ping_after_registration: Option<Arc<Notify>>,
    pub(super) guild_uploads: Arc<Mutex<Vec<GuildUpload>>>,
    channel_overwrites: Arc<Mutex<HashMap<String, Value>>>,
}

impl Discord {
    pub(super) async fn set_channel_permissions(
        &self,
        guild_id: &str,
        actor: Permissions,
        bot: Permissions,
    ) {
        let overwrites: Vec<_> = [(APP_OWNER, actor), (BOT, bot)]
            .into_iter()
            .map(|(id, allow)| json!({"id": id, "type": 1, "allow": allow.bits().to_string(), "deny": "0"}))
            .collect();
        self.channel_overwrites
            .lock()
            .await
            .insert(channel_for(guild_id).to_owned(), json!(overwrites));
    }

    async fn channel_response(&self, guild_id: &str, channel_id: &str) -> Value {
        let mut response = channel(guild_id, channel_id);
        if let Some(overwrites) = self.channel_overwrites.lock().await.get(channel_id) {
            response["permission_overwrites"] = overwrites.clone();
        }
        response
    }
}

async fn rest(
    State(discord): State<Discord>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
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
        (Method::GET, "/channels/210") => discord.channel_response(GUILD, CHANNEL).await,
        (Method::GET, "/channels/220") => {
            discord.channel_response(OTHER_GUILD, OTHER_CHANNEL).await
        }
        (Method::PUT, "/applications/310/commands") => {
            let definitions: Vec<Value> = serde_json::from_slice(&body).unwrap();
            if let Some(registered) = &discord.ping_after_registration
                && definitions
                    .iter()
                    .any(|definition| definition["name"] == "ping")
            {
                registered.notify_one();
            }
            json!([])
        }
        (Method::GET, member) if member.starts_with("/guilds/") && member.contains("/members/") => {
            let id = member.rsplit('/').next().unwrap();
            assert!([BOT, APP_OWNER, GUILD_OWNER].contains(&id));
            json!({"user": user(id), "roles": [], "joined_at": "2026-01-01T00:00:00Z",
                "deaf": false, "mute": false, "flags": 0, "pending": false})
        }
        (Method::POST, "/channels/210/messages" | "/channels/220/messages") => {
            let Some(content_type) = headers
                .get(CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .filter(|value| value.starts_with("multipart/form-data;"))
            else {
                return StatusCode::NOT_FOUND.into_response();
            };
            let channel_id = path.split('/').nth(2).unwrap();
            discord.guild_uploads.lock().await.push(GuildUpload {
                channel_id: channel_id.to_owned(),
                content_type: content_type.to_owned(),
                body,
            });
            message(channel_id, BOT, "")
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
        (Method::POST, callback)
            if callback.starts_with("/interactions/") && callback.ends_with("/callback") =>
        {
            if !discord
                .acknowledgements
                .lock()
                .await
                .insert(callback.to_owned())
            {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({
                        "code": 40060, "message": "Interaction has already been acknowledged."
                    })),
                )
                    .into_response();
            }
            let request: Value = serde_json::from_slice(&body).unwrap();
            if request["type"] == 4 {
                discord
                    .interaction_messages
                    .lock()
                    .await
                    .push(request["data"].clone());
            }
            return StatusCode::NO_CONTENT.into_response();
        }
        (Method::POST, followup) if followup.starts_with("/webhooks/310/fixture-interaction") => {
            let request: Value = serde_json::from_slice(&body).unwrap();
            discord
                .interaction_messages
                .lock()
                .await
                .push(request.clone());
            message(DM_CHANNEL, BOT, request["content"].as_str().unwrap())
        }
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    Json(payload).into_response()
}

async fn gateway(State(discord): State<Discord>, ws: WebSocketUpgrade) -> Response {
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
        if let Some(registered) = &discord.ping_after_registration {
            registered.notified().await;
            for event in [
                json!({"op": 0, "s": 2, "t": "GUILD_CREATE", "d": guild(GUILD, CHANNEL)}),
                json!({"op": 0, "s": 3, "t": "INTERACTION_CREATE",
                    "d": interaction_payload("610", GUILD, "ping", None, vec![])}),
            ] {
                socket
                    .send(SocketMessage::Text(event.to_string().into()))
                    .await
                    .unwrap();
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

pub(super) async fn bootstrap(scripts_dir: &Path, database_url: Option<String>) -> AppState {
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
        database_url,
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

pub(super) struct Gateway {
    pub(super) ctx: Context,
    pub(super) discord: Discord,
    manager: Arc<serenity::all::ShardManager>,
    client: tokio::task::JoinHandle<()>,
    server: tokio::task::JoinHandle<()>,
}

impl Discord {
    pub(super) async fn start(
        ping_after_registration: bool,
    ) -> (Self, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let discord = Discord {
            address: listener.local_addr().unwrap(),
            direct_messages: Default::default(),
            interaction_messages: Default::default(),
            acknowledgements: Default::default(),
            guild_uploads: Default::default(),
            channel_overwrites: Default::default(),
            ping_after_registration: ping_after_registration.then(|| Arc::new(Notify::new())),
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
        (discord, server)
    }

    pub(super) fn http(&self) -> serenity::all::Http {
        HttpBuilder::new("mock-token")
            .proxy(format!("http://{}", self.address))
            .ratelimiter_disabled(true)
            .build()
    }
}

impl Gateway {
    pub(super) async fn start() -> Self {
        let (discord, server) = Discord::start(false).await;
        let (ready_tx, ready_rx) = oneshot::channel();
        let mut client =
            serenity::client::ClientBuilder::new_with_http(discord.http(), GatewayIntents::all())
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
            ctx.cache.update(
                &mut serde_json::from_value::<GuildCreateEvent>(guild(id, channel)).unwrap(),
            );
        }
        Self {
            ctx,
            discord,
            manager,
            client,
            server,
        }
    }

    pub(super) async fn stop(self) {
        self.manager.shutdown_all().await;
        self.client.await.unwrap();
        self.server.abort();
    }
}

pub(super) async fn dispatch(
    handler: &Handler,
    ctx: &Context,
    id: &str,
    sender: &str,
    guild_id: &str,
    content: &str,
) {
    let mut event = message(channel_for(guild_id), sender, content);
    event["id"] = json!(id);
    event["guild_id"] = json!(guild_id);
    handler
        .message(
            ctx.clone(),
            serde_json::from_value::<Message>(event).unwrap(),
        )
        .await;
}

pub(super) fn interaction(
    id: &str,
    guild_id: &str,
    root: &str,
    leaf: Option<&str>,
    options: Vec<Value>,
) -> Interaction {
    serde_json::from_value(interaction_payload(id, guild_id, root, leaf, options)).unwrap()
}

fn interaction_payload(
    id: &str,
    guild_id: &str,
    root: &str,
    leaf: Option<&str>,
    options: Vec<Value>,
) -> Value {
    let options = match leaf {
        Some(leaf) => vec![json!({"type": 1, "name": leaf, "options": options})],
        None => options,
    };
    let permissions = (Permissions::VIEW_CHANNEL | Permissions::USE_APPLICATION_COMMANDS)
        .bits()
        .to_string();
    json!({
        "type": 2, "id": id, "application_id": BOT, "token": "fixture-interaction",
        "version": 1, "guild_id": guild_id, "channel_id": channel_for(guild_id), "locale": "en-US",
        "app_permissions": permissions, "entitlements": [], "attachment_size_limit": 10485760,
        "member": {"user": user(APP_OWNER), "roles": [], "permissions": permissions,
            "flags": 0, "deaf": false, "mute": false},
        "data": {"id": "411", "type": 1, "name": root, "options": options}
    })
}

fn channel_for(guild_id: &str) -> &str {
    match guild_id {
        GUILD => CHANNEL,
        OTHER_GUILD => OTHER_CHANNEL,
        _ => panic!("unknown fixture guild"),
    }
}
