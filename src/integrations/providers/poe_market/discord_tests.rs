use std::{collections::BTreeMap, sync::Arc, time::Duration};

use axum::{
    Json, Router,
    extract::{State, WebSocketUpgrade, ws},
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use serenity::{
    all::{
        Context, EventHandler, GatewayIntents, GuildCreateEvent, Interaction, Permissions, Ready,
    },
    client::ClientBuilder,
    http::HttpBuilder,
};
use sqlx::{PgPool, Postgres, migrate::MigrateDatabase};
use tokio::sync::{Mutex, oneshot};

use super::{deliver_pending_watches, record, watches};
use crate::{
    AppState,
    config::Config,
    datetime::Timestamp,
    discord::{Handler, commands},
    integrations::providers::gaming_hub::{
        CatalogStatus, CurrencyQuote, EconomyCategory, EconomyData, PoeGame, PriceSnapshot,
        pob::GuildMember,
    },
    storage::{LinkedAccount, Storage, UpdateModuleSettingsParams},
};

const OWNER: &str = "201";
const PEER: &str = "202";
const DEPARTED: &str = "203";
const BOT: &str = "299";

type Calls = Arc<Mutex<Vec<(Method, String, Value)>>>;

#[derive(Clone)]
struct Mock {
    port: u16,
    calls: Calls,
}

struct Scenario {
    ctx: Context,
    handler: Handler,
    state: AppState,
    mock: Mock,
    shards: Arc<serenity::all::ShardManager>,
    server: tokio::task::JoinHandle<()>,
    gateway: tokio::task::JoinHandle<serenity::Result<()>>,
    next_id: u64,
}

impl Scenario {
    async fn start(database_url: Option<String>) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let bind = listener.local_addr().unwrap();
        let mock = Mock {
            port: bind.port(),
            calls: Calls::default(),
        };
        let app = Router::new()
            .route("/gateway/ws", axum::routing::get(gateway_socket))
            .fallback(mock_discord)
            .with_state(mock.clone());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let proxy = format!("http://{bind}");
        let http = HttpBuilder::new("mock-fixture")
            .application_id(91.into())
            .proxy(proxy.clone())
            .ratelimiter_disabled(true)
            .build();
        let (ready_tx, ready_rx) = oneshot::channel();
        let mut client = ClientBuilder::new_with_http(http, GatewayIntents::GUILDS)
            .event_handler(CaptureReady(Mutex::new(Some(ready_tx))))
            .await
            .unwrap();
        let shards = client.shard_manager.clone();
        let gateway = tokio::spawn(async move { client.start().await });
        let ctx = tokio::time::timeout(Duration::from_secs(8), ready_rx)
            .await
            .unwrap()
            .unwrap();
        for guild in ["100", "110"] {
            let mut payload = guild_payload(guild);
            payload["channels"] = json!([channel_payload(guild)]);
            payload["joined_at"] = json!("2026-01-01T00:00:00Z");
            payload["large"] = json!(false);
            payload["member_count"] = json!(2);
            for field in [
                "members",
                "voice_states",
                "threads",
                "presences",
                "stage_instances",
                "guild_scheduled_events",
            ] {
                payload[field] = json!([]);
            }
            ctx.cache
                .update(&mut serde_json::from_value::<GuildCreateEvent>(payload).unwrap());
        }
        let state = AppState::bootstrap(Config {
            discord_token: String::new(),
            discord_application_id: 91,
            discord_client_id: "91".into(),
            discord_client_secret: String::new(),
            discord_oauth_redirect_url: format!("{proxy}/auth/discord/callback"),
            discord_dev_guild_id: None,
            dashboard_bind: bind,
            dashboard_public_url: proxy.clone(),
            database_url,
            scripts_dir: "scripts".into(),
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
            discord_api_base_url: proxy,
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
        .unwrap();
        let handler = Handler::new(state.clone());
        Self {
            ctx,
            handler,
            state,
            mock,
            shards,
            server,
            gateway,
            next_id: 300,
        }
    }

    async fn configure(&self, guild: &str, module: &str, config: Value) {
        self.state
            .storage
            .update_module_settings_with_audit(UpdateModuleSettingsParams {
                guild_id: guild,
                module_id: module,
                enabled: true,
                config,
                actor_id: Some(OWNER),
                audit_event: "synthetic_setup",
                audit_data: json!({}),
            })
            .await
            .unwrap();
    }

    async fn slash(&mut self, guild: &str, actor: &str, leaf: &str, options: Value) -> Value {
        self.next_id += 1;
        let scope = format!("fixture-{}", self.next_id);
        let (name, options) = if leaf == "server_links" {
            ("links", json!([]))
        } else {
            (
                "poe",
                json!([{"type": 1, "name": leaf, "options": options}]),
            )
        };
        let permissions = Permissions::all().bits().to_string();
        let event: Interaction = serde_json::from_value(json!({
            "type":2, "id":self.next_id.to_string(), "application_id":"91", "token":scope, "version":1,
            "guild_id":guild, "channel_id":guild_channel(guild), "locale":"en-US",
            "app_permissions":permissions, "entitlements":[], "attachment_size_limit":10485760,
            "member":{"user":user(actor), "roles":[], "permissions":permissions, "flags":0, "deaf":false, "mute":false},
            "data":{"id":"92", "type":1, "name":name, "options":options}
        })).unwrap();
        self.handler
            .interaction_create(self.ctx.clone(), event)
            .await;
        let calls = self.mock.calls.lock().await;
        calls
            .iter()
            .rev()
            .find_map(|(_, path, body)| {
                if path.starts_with(&format!("/api/v10/webhooks/91/{scope}")) {
                    Some(body.clone())
                } else if path.contains(&scope) && path.ends_with("/callback") {
                    Some(body["data"].clone())
                } else {
                    None
                }
            })
            .expect("Discord response")
    }

    async fn prefix(&mut self, guild: &str, actor: &str, content: &str) -> Value {
        self.next_id += 1;
        let message = serde_json::from_value(message_payload(
            &self.next_id.to_string(),
            &guild_channel(guild),
            Some(guild),
            actor,
            content,
        ))
        .unwrap();
        let first = self.mock.calls.lock().await.len();
        self.handler.message(self.ctx.clone(), message).await;
        self.mock.calls.lock().await[first..]
            .iter()
            .find_map(|(method, path, body)| {
                (method == Method::POST
                    && path == &format!("/api/v10/channels/{}/messages", dm_channel(actor)))
                    .then(|| body.clone())
            })
            .expect("private prefix response")
    }

    async fn finish(self) {
        if let Storage::Postgres(store) = &self.state.storage {
            store.pool().close().await;
        }
        self.shards.shutdown_all().await;
        self.gateway.abort();
        self.server.abort();
    }
}

struct CaptureReady(Mutex<Option<oneshot::Sender<Context>>>);

#[serenity::async_trait]
impl EventHandler for CaptureReady {
    async fn ready(&self, ctx: Context, _: Ready) {
        if let Some(tx) = self.0.lock().await.take() {
            let _ = tx.send(ctx);
        }
    }
}

async fn gateway_socket(ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(|mut socket| async move {
        let hello = json!({"op":10,"d":{"heartbeat_interval":45000}});
        socket
            .send(ws::Message::Text(hello.to_string().into()))
            .await
            .unwrap();
        while let Some(Ok(ws::Message::Text(message))) = socket.recv().await {
            if serde_json::from_str::<Value>(&message).unwrap()["op"] == 2 {
                let ready = json!({
                    "op":0,"s":1,"t":"READY",
                    "d":{"v":10,"user":user(BOT),"guilds":[],"session_id":"fixture",
                        "resume_gateway_url":"ws://127.0.0.1/gateway/ws",
                        "application":{"id":"91","flags":0}}
                });
                socket
                    .send(ws::Message::Text(ready.to_string().into()))
                    .await
                    .unwrap();
                break;
            }
        }
        while let Some(Ok(_)) = socket.recv().await {}
    })
}

fn user(id: &str) -> Value {
    json!({"id":id,"username":"Synthetic","discriminator":"0000","avatar":null,"bot":id == BOT})
}

fn guild_channel(guild: &str) -> String {
    (guild.parse::<u64>().unwrap() + 1).to_string()
}

fn dm_channel(actor: &str) -> String {
    (actor.parse::<u64>().unwrap() + 500).to_string()
}

fn channel_payload(guild: &str) -> Value {
    json!({"id":guild_channel(guild),"guild_id":guild,"type":0,"name":"fixture","position":0,"permission_overwrites":[]})
}

fn guild_payload(guild: &str) -> Value {
    let permissions = (Permissions::VIEW_CHANNEL
        | Permissions::SEND_MESSAGES
        | Permissions::USE_APPLICATION_COMMANDS)
        .bits()
        .to_string();
    json!({
        "id":guild,"name":"Synthetic server","owner_id":"298","verification_level":0,"default_message_notifications":0,
        "explicit_content_filter":0,"afk_timeout":300,"mfa_level":0,"system_channel_flags":0,"nsfw_level":0,
        "premium_tier":0,"preferred_locale":"en-US","emojis":[],"stickers":[],"features":[],
        "premium_progress_bar_enabled":false,"roles":[{"id":guild,"name":"@everyone","color":0,
            "colors":{"primary_color":0},"position":0,"permissions":permissions,"hoist":false,"managed":false,"mentionable":false,"flags":0}]
    })
}

fn message_payload(
    id: &str,
    channel: &str,
    guild: Option<&str>,
    actor: &str,
    content: &str,
) -> Value {
    json!({
        "id":id,"guild_id":guild,"channel_id":channel,"author":user(actor),"content":content,
        "timestamp":"2026-01-01T00:00:00Z","tts":false,"mention_everyone":false,"mentions":[],
        "mention_roles":[],"attachments":[],"embeds":[],"pinned":false,"type":0
    })
}

async fn mock_discord(
    State(mock): State<Mock>,
    method: Method,
    uri: Uri,
    body: axum::body::Bytes,
) -> Response {
    let body = serde_json::from_slice::<Value>(&body).unwrap_or(Value::Null);
    let path = uri.path();
    mock.calls
        .lock()
        .await
        .push((method.clone(), path.to_owned(), body.clone()));
    let parts: Vec<_> = path
        .trim_start_matches("/api/v10/")
        .trim_end_matches('/')
        .split('/')
        .collect();
    match (method, parts.as_slice()) {
        (Method::GET, ["gateway"]) | (Method::GET, ["gateway", "bot"]) => Json(json!({
            "url":format!("ws://127.0.0.1:{}/gateway/ws", mock.port),
            "shards":1,"session_start_limit":{"total":1000,"remaining":999,"reset_after":14400000,"max_concurrency":1}
        })).into_response(),
        (Method::GET, ["users", "@me"]) => Json(user(BOT)).into_response(),
        (Method::GET, ["guilds", guild]) => Json(guild_payload(guild)).into_response(),
        (Method::GET, ["guilds", _, "members", DEPARTED]) => discord_error(StatusCode::NOT_FOUND),
        (Method::GET, ["guilds", _, "members", actor]) => Json(json!({
            "user":user(actor),"roles":[],"joined_at":"2026-01-01T00:00:00Z","flags":0,"deaf":false,"mute":false
        })).into_response(),
        (Method::GET, ["channels", "101"]) => Json(channel_payload("100")).into_response(),
        (Method::GET, ["channels", "111"]) => Json(channel_payload("110")).into_response(),
        (Method::PUT, ["applications", "91", "commands"]) => Json(json!([])).into_response(),
        (Method::POST, ["interactions", _, _, "callback"]) => StatusCode::NO_CONTENT.into_response(),
        (Method::POST, ["users", "@me", "channels"]) => {
            let actor = body["recipient_id"].as_str().unwrap();
            Json(json!({"id":dm_channel(actor),"type":1,"recipients":[user(actor)]})).into_response()
        }
        (Method::POST, ["channels", "702", "messages"]) if body["content"].as_str().unwrap().starts_with("PoE ") => {
            discord_error(StatusCode::INTERNAL_SERVER_ERROR)
        }
        (Method::POST, ["channels", channel, "messages"]) => {
            Json(message_payload("401", channel, None, BOT, body["content"].as_str().unwrap_or_default())).into_response()
        }
        (Method::POST, ["webhooks", "91", _]) | (Method::PATCH, ["webhooks", "91", _, "messages", "@original"]) => {
            Json(message_payload("402", "101", None, BOT, body["content"].as_str().unwrap_or_default())).into_response()
        }
        _ => discord_error(StatusCode::NOT_FOUND),
    }
}

fn discord_error(status: StatusCode) -> Response {
    (
        status,
        Json(json!({"message":"Synthetic Discord error","code":0})),
    )
        .into_response()
}

fn text_option(name: &str, value: &str) -> Value {
    json!({"type":3,"name":name,"value":value})
}

fn assert_reply(reply: &Value, text: &str, slash: bool) {
    assert!(
        reply["content"].as_str().unwrap_or_default().contains(text),
        "{reply}"
    );
    assert_eq!(reply["allowed_mentions"]["parse"], json!([]), "{reply}");
    if slash {
        assert_eq!(reply["flags"].as_u64().unwrap() & 64, 64, "{reply}");
    }
}

#[tokio::test]
async fn discord_memberlinks_self_service_and_denials_preserve_server_links() {
    let mut test = Scenario::start(None).await;
    commands::register(&test.ctx, &test.state).await.unwrap();
    {
        let calls = test.mock.calls.lock().await;
        let payload = calls
            .iter()
            .find(|(method, path, _)| method == Method::PUT && path.ends_with("/commands"))
            .unwrap()
            .2
            .as_array()
            .unwrap();
        assert_eq!(
            payload
                .iter()
                .filter(|command| command["name"] == "links")
                .count(),
            1
        );
        let poe = payload
            .iter()
            .find(|command| command["name"] == "poe")
            .unwrap();
        for leaf in ["links", "watchlist"] {
            assert!(
                poe["options"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|option| option["name"] == leaf && option["type"] == 1)
            );
        }
    }
    for guild in ["100", "110"] {
        test.configure(guild, "host.command_router", json!({}))
            .await;
        test.configure(guild, "memberlinks", json!({})).await;
    }
    let mut set = vec![
        text_option("operation", "set"),
        text_option("provider", "poe_account"),
        text_option("value", "Example#1234"),
    ];
    let reply = test.slash("100", OWNER, "links", json!(set)).await;
    assert_reply(&reply, "Saved your poe_account profile", true);
    let reply = test.prefix("100", OWNER, "!links list").await;
    assert_reply(&reply, "Example%231234", false);
    let reply = test
        .prefix("100", OWNER, "!links set poe_account Replacement#2345")
        .await;
    assert_reply(&reply, "Saved your poe_account profile", false);

    let reply = test.slash("100", PEER, "links", json!([])).await;
    assert_reply(&reply, "You have no PoE profiles", true);
    let reply = test.slash("110", OWNER, "links", json!([])).await;
    assert_reply(&reply, "You have no PoE profiles", true);
    let reply = test.prefix("100", PEER, "!links list <@201>").await;
    assert_reply(&reply, "Invalid command arguments", false);
    set.push(json!({"type":6,"name":"user","value":OWNER}));
    let reply = test.slash("100", PEER, "links", json!(set)).await;
    assert_reply(&reply, "You can only manage your own profiles", true);
    let reply = test
        .slash(
            "100",
            PEER,
            "links",
            json!([
                text_option("operation", "set"),
                text_option("provider", "poe_account"),
                text_option("value", "Replacement#2345")
            ]),
        )
        .await;
    assert_reply(
        &reply,
        "That account is already linked to another member",
        true,
    );
    let linked = test
        .state
        .storage
        .get_linked_account("100", OWNER, "poe_account")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(linked.provider_subject, "Replacement#2345");

    let reply = test.prefix("100", OWNER, "!links remove poe_account").await;
    assert_reply(&reply, "Removed your poe_account profile", false);
    assert!(
        test.state
            .storage
            .get_linked_account("100", OWNER, "poe_account")
            .await
            .unwrap()
            .is_none()
    );
    test.state
        .storage
        .link_account(LinkedAccount {
            id: uuid::Uuid::new_v4(),
            guild_id: "110".into(),
            discord_user_id: OWNER.into(),
            provider: "poe_account".into(),
            provider_subject: "Verified#3456".into(),
            verified_at: Timestamp::now(),
            synced_role_id: None,
            attributes: json!({"verified":true}),
        })
        .await
        .unwrap();
    let reply = test
        .slash(
            "110",
            OWNER,
            "links",
            json!([
                text_option("operation", "remove"),
                text_option("provider", "poe_account")
            ]),
        )
        .await;
    assert_reply(
        &reply,
        "You have no self-reported poe_account profile",
        true,
    );
    let reply = test
        .slash(
            "110",
            OWNER,
            "links",
            json!([
                text_option("operation", "set"),
                text_option("provider", "poe_account"),
                text_option("value", "Replacement#2345"),
            ]),
        )
        .await;
    assert_reply(&reply, "A verified profile is already linked", true);
    assert!(
        test.state
            .storage
            .get_linked_account("110", OWNER, "poe_account")
            .await
            .unwrap()
            .is_some()
    );
    test.configure(
        "100",
        "server_info",
        json!({
            "links":"https://example.test/server", "ephemeral_responses":true
        }),
    )
    .await;
    let reply = test.slash("100", OWNER, "server_links", json!([])).await;
    assert_reply(&reply, "https://example.test/server", true);
    test.finish().await;
}

#[tokio::test]
async fn discord_watchlist_transitions_deliver_once_to_current_members() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("Skipping Discord watch delivery test because DATABASE_URL is unset");
        return;
    };
    let url = create_discord_fixture(&url).await;
    let fixture_url = url.to_string();
    let result = tokio::spawn(async move { exercise_watchlist(fixture_url).await }).await;
    Postgres::drop_database(url.as_str()).await.unwrap();
    result.unwrap();
}

async fn create_discord_fixture(source: &str) -> url::Url {
    let options = source.parse::<sqlx::postgres::PgConnectOptions>().unwrap();
    assert!(
        options.get_socket().is_none()
            && matches!(
                options.get_host(),
                "127.0.0.1" | "localhost" | "[::1]" | "::1"
            ),
        "Discord market tests require a loopback PostgreSQL instance"
    );
    let mut url = url::Url::parse(source).unwrap();
    let database = format!("poe_discord_{}", uuid::Uuid::new_v4().simple());
    url.set_path(&format!("/{database}"));
    url.query_pairs_mut().append_pair("dbname", &database);
    Postgres::create_database(url.as_str()).await.unwrap();
    url
}

#[tokio::test]
async fn discord_trend_reads_recorded_prices_after_reconnect() {
    let Ok(source) = std::env::var("DATABASE_URL") else {
        eprintln!("Skipping Discord price history test because DATABASE_URL is unset");
        return;
    };
    // Seed the real command's global provider cache in a separate test process.
    if std::env::var_os("POE_TREND_FIXTURE_CHILD").is_none() {
        let (_, test) = concat!(
            module_path!(),
            "::discord_trend_reads_recorded_prices_after_reconnect"
        )
        .split_once("::")
        .unwrap();
        let result = tokio::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test, "--nocapture"])
            .env("POE_TREND_FIXTURE_CHILD", "1")
            .output()
            .await
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed; 0 failed"));
        return;
    }
    let url = create_discord_fixture(&source).await;
    let result = tokio::spawn(exercise_trend(url.to_string())).await;
    Postgres::drop_database(url.as_str()).await.unwrap();
    result.unwrap();
}

async fn exercise_trend(url: String) {
    use crate::integrations::providers::gaming_hub::{
        global_poe_economy, tests::seed_fixture_markets,
    };
    seed_fixture_markets(global_poe_economy().unwrap()).await;
    let mut test = Scenario::start(Some(url.clone())).await;
    test.configure("100", "host.command_router", json!({}))
        .await;
    test.configure("100", "poe_economy", json!({"league_poe2":"Fixture Two"}))
        .await;
    let empty = test.prefix("100", OWNER, "!trend poe2 div").await;
    assert_reply(
        &empty,
        "Divine Orb: 140.00 Chaos Orbs · +5.0% in Exalted Orb",
        false,
    );
    assert!(!empty["content"].as_str().unwrap().contains("Recorded"));

    let Storage::Postgres(store) = &test.state.storage else {
        panic!("requires isolated PostgreSQL")
    };
    let now = Timestamp::from_second(Timestamp::now().as_second()).unwrap();
    for (game, league, item, age, price) in [
        (2_i16, "fixture two", "divine orb", 10, 113.0),
        (2, "fixture two", "divine orb", 20, 112.0),
        (2, "fixture two", "divine orb", 30, 111.0),
        (2, "fixture two", "divine orb", 40, 110.0),
        (1, "fixture two", "divine orb", 1, 999.0),
        (2, "other league", "divine orb", 2, 998.0),
        (2, "fixture two", "chaos orb", 3, 997.0),
        (2, "fixture two", "divine orb", -300, 996.0),
        (2, "fixture two", "divine orb", 31 * 86400, 995.0),
    ] {
        sqlx::query(
            "INSERT INTO poe_price_history (game, league, item_key, captured_at, price)
                     VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(game)
        .bind(league)
        .bind(item)
        .bind(now - jiff::SignedDuration::from_secs(age))
        .bind(price)
        .execute(store.pool())
        .await
        .unwrap();
    }
    let prefix = test.prefix("100", OWNER, "!trend poe2 div").await;
    assert_reply(&prefix, "+5.0% in Exalted Orb", false);
    let mut expected = empty["content"].as_str().unwrap().to_owned();
    for (age, price) in [(10, 113.0), (20, 112.0), (30, 111.0)] {
        let second = (now - jiff::SignedDuration::from_secs(age)).as_second();
        expected.push_str(&format!(
            "\nRecorded <t:{second}:f> · {price:.2} Chaos Orbs"
        ));
    }
    assert_eq!(prefix["content"], expected);
    test.finish().await;

    let mut reopened = Scenario::start(Some(url)).await;
    let slash = reopened
        .slash(
            "100",
            OWNER,
            "trend",
            json!([text_option("game", "poe2"), text_option("item", "divi")]),
        )
        .await;
    assert_reply(&slash, &expected, true);
    assert_eq!(slash["content"], expected);
    let Storage::Postgres(store) = &reopened.state.storage else {
        unreachable!()
    };
    sqlx::query("DELETE FROM poe_price_history WHERE captured_at >= NOW() - INTERVAL '30 days'")
        .execute(store.pool())
        .await
        .unwrap();
    let expired = reopened.prefix("100", OWNER, "!trend poe2 div").await;
    assert_eq!(expired["content"], empty["content"]);
    reopened.finish().await;
}

async fn exercise_watchlist(url: String) {
    let mut test = Scenario::start(Some(url)).await;
    let Storage::Postgres(store) = &test.state.storage else {
        panic!("requires isolated PostgreSQL")
    };
    let pool: PgPool = store.pool().clone();
    test.configure("100", "host.command_router", json!({}))
        .await;
    test.configure("100", "poe_economy", json!({"watch_dms_enabled":true}))
        .await;
    test.configure("110", "poe_economy", json!({})).await;
    let setup = |game, direction| {
        json!([
            text_option("operation","set"), text_option("game",game), text_option("item","Divine Orb"),
            text_option("direction",direction), {"type":10,"name":"threshold","value":100.0},
            text_option("league","Standard"),
        ])
    };
    let reply = test
        .prefix(
            "100",
            OWNER,
            r#"!watchlist set poe2 "Divine Orb" above 100 "Standard 2""#,
        )
        .await;
    assert_reply(&reply, "Saved poe2 price watch", false);
    let reply = test
        .slash("100", OWNER, "watchlist", setup("poe1", "above"))
        .await;
    assert_reply(&reply, "Saved poe1 price watch", true);
    for (guild, actor, direction) in [
        ("100", PEER, "below"),
        ("100", DEPARTED, "above"),
        ("110", OWNER, "above"),
    ] {
        let reply = test
            .slash(guild, actor, "watchlist", setup("poe2", direction))
            .await;
        assert_reply(&reply, "Saved poe2 price watch", true);
    }
    let start = Timestamp::now() + jiff::SignedDuration::from_secs(1);
    let sample = |price, second, status| {
        let time = start + jiff::SignedDuration::from_secs(second);
        EconomyData {
            status,
            observed_at: time,
            confirmed_at: time,
            value: Arc::new(PriceSnapshot {
                game: PoeGame::Poe2,
                league: "Standard".into(),
                category: EconomyCategory::Currency,
                exchange: None,
                prices: BTreeMap::from([(
                    "divine orb".into(),
                    CurrencyQuote {
                        name: "Divine Orb".into(),
                        chaos: price,
                        change: None,
                    },
                )]),
            }),
        }
    };
    record(&pool, &sample(100.0, 0, CatalogStatus::Stale), None)
        .await
        .unwrap();
    deliver_pending_watches(&pool, &test.ctx.http, None)
        .await
        .unwrap();
    assert!(delivery_attempts(&test.mock).await.is_empty());

    let crossing = sample(100.0, 1, CatalogStatus::Fresh);
    record(&pool, &crossing, None).await.unwrap();
    let (a, b) = tokio::join!(
        deliver_pending_watches(&pool, &test.ctx.http, Some("100")),
        deliver_pending_watches(&pool, &test.ctx.http, Some("100")),
    );
    a.unwrap();
    b.unwrap();
    let attempted = delivery_attempts(&test.mock).await;
    assert_eq!(attempted.len(), 2, "{attempted:?}");
    assert!(
        attempted
            .iter()
            .any(|(path, body)| path.ends_with("/701/messages")
                && body["content"].as_str().unwrap().contains("(above 100)"))
    );
    assert!(
        attempted
            .iter()
            .any(|(path, body)| path.ends_with("/702/messages")
                && body["content"].as_str().unwrap().contains("(below 100)"))
    );
    for (_, body) in attempted {
        assert_eq!(body["enforce_nonce"], true);
        assert_eq!(body["allowed_mentions"]["parse"], json!([]));
    }
    for (guild, user, game, status) in [
        ("100", OWNER, PoeGame::Poe2, Some("sent")),
        ("100", PEER, PoeGame::Poe2, Some("uncertain")),
        ("100", DEPARTED, PoeGame::Poe2, Some("unavailable")),
        ("100", OWNER, PoeGame::Poe1, None),
        ("110", OWNER, PoeGame::Poe2, None),
    ] {
        let list = watches(&pool, GuildMember::new(guild, user).unwrap(), game)
            .await
            .unwrap();
        assert_eq!(list[0].notification_status.as_deref(), status);
    }
    record(&pool, &crossing, None).await.unwrap();
    let restarted_http = HttpBuilder::new("mock-fixture")
        .proxy(format!("http://127.0.0.1:{}", test.mock.port))
        .ratelimiter_disabled(true)
        .build();
    deliver_pending_watches(&pool, &restarted_http, None)
        .await
        .unwrap();
    assert_eq!(delivery_attempts(&test.mock).await.len(), 2);

    let reply = test
        .slash(
            "100",
            OWNER,
            "watchlist",
            json!([text_option("game", "poe2")]),
        )
        .await;
    assert_reply(&reply, "DM sent", true);
    let reply = test
        .prefix(
            "100",
            OWNER,
            r#"!watchlist remove poe2 "Divine Orb" Standard"#,
        )
        .await;
    assert_reply(&reply, "Removed poe2 price watch", false);
    assert!(
        watches(
            &pool,
            GuildMember::new("100", OWNER).unwrap(),
            PoeGame::Poe2
        )
        .await
        .unwrap()
        .is_empty()
    );
    assert_eq!(
        watches(&pool, GuildMember::new("100", PEER).unwrap(), PoeGame::Poe2)
            .await
            .unwrap()
            .len(),
        1
    );
    test.finish().await;
}

async fn delivery_attempts(mock: &Mock) -> Vec<(String, Value)> {
    mock.calls
        .lock()
        .await
        .iter()
        .filter(|(method, path, body)| {
            method == Method::POST
                && path.contains("/channels/")
                && body["content"]
                    .as_str()
                    .is_some_and(|text| text.starts_with("PoE 2 price alert"))
        })
        .map(|(_, path, body)| (path.clone(), body.clone()))
        .collect()
}
