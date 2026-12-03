use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use axum::{
    Json, Router,
    body::to_bytes,
    extract::{Request, State},
    http::{Method, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use serenity::all::{Cache, GuildCreateEvent, HttpBuilder, ReadyEvent};
use sqlx::postgres::PgConnectOptions;

use super::*;

const GUILD: &str = "7101";
const FOREIGN: &str = "7102";
const BLESSING_CHANNEL: &str = "7301";
const EMPTY_ROOM: &str = "8102";
const DELIVERED: u64 = 7601;

#[derive(Default)]
struct DiscordFixture {
    messages: Vec<Value>,
    deleted: Vec<String>,
}

fn user(id: &str, bot: bool) -> Value {
    json!({"id": id, "username": "Fixture", "discriminator": "0000", "bot": bot})
}

fn discord_cache() -> Cache {
    let cache = Cache::new();
    let mut ready: ReadyEvent = serde_json::from_value(json!({
        "v": 10, "user": user("91", true), "guilds": [],
        "session_id": "fixture_session", "resume_gateway_url": "ws://127.0.0.1",
        "application": {"id": "91", "flags": 0}
    }))
    .unwrap();
    cache.update(&mut ready);
    for (guild, voice, empty, members) in [
        (GUILD, "8101", EMPTY_ROOM, ["7711", "7712"]),
        (FOREIGN, "8201", "8202", ["7721", "7722"]),
    ] {
        let voice_states = members.map(|id| {
            json!({
                "guild_id": guild, "channel_id": voice, "user_id": id, "session_id": "fixture_live",
                "deaf": false, "mute": false, "self_deaf": false, "self_mute": false,
                "self_video": false, "suppress": false, "request_to_speak_timestamp": null
            })
        });
        let members = members.map(|id| {
            json!({
                "user": user(id, false), "roles": [], "joined_at": "2026-01-01T00:00:00Z",
                "deaf": false, "mute": false, "flags": 0
            })
        });
        let mut event: GuildCreateEvent = serde_json::from_value(json!({
            "id": guild, "name": "Fixture guild", "owner_id": "92", "roles": [],
            "emojis": [], "stickers": [], "features": [], "verification_level": 0,
            "default_message_notifications": 0, "explicit_content_filter": 0,
            "afk_timeout": 300, "system_channel_flags": 0, "preferred_locale": "en-US",
            "mfa_level": 0, "nsfw_level": 0, "premium_tier": 0,
            "premium_progress_bar_enabled": false, "large": false, "unavailable": false,
            "member_count": 2, "joined_at": "2026-01-01T00:00:00Z",
            "threads": [], "presences": [], "stage_instances": [], "guild_scheduled_events": [],
            "channels": [
                {"id": voice, "guild_id": guild, "name": "Occupied", "type": 2, "permission_overwrites": []},
                {"id": empty, "guild_id": guild, "name": "Empty", "type": 2, "permission_overwrites": []}
            ],
            "members": members, "voice_states": voice_states
        })).unwrap();
        cache.update(&mut event);
    }
    cache
}

async fn discord_rest(
    State(state): State<Arc<Mutex<DiscordFixture>>>,
    request: Request,
) -> Response {
    let path = request.uri().path().trim_start_matches("/api/v10");
    let channel = |id, kind| {
        Json(json!({
        "id": id, "guild_id": GUILD, "name": "Fixture", "type": kind, "permission_overwrites": []
    })).into_response()
    };
    match (request.method(), path) {
        (&Method::GET, "/users/@me") => Json(user("91", true)).into_response(),
        (&Method::GET, "/channels/7301") => channel(BLESSING_CHANNEL, 0),
        (&Method::GET, "/channels/8102") => {
            if state.lock().unwrap().deleted.is_empty() {
                channel(EMPTY_ROOM, 2)
            } else {
                (
                    StatusCode::NOT_FOUND,
                    Json(json!({"code": 10003, "message": "Unknown Channel"})),
                )
                    .into_response()
            }
        }
        (&Method::DELETE, "/channels/8102") => {
            state.lock().unwrap().deleted.push(EMPTY_ROOM.to_owned());
            StatusCode::BAD_GATEWAY.into_response()
        }
        (&Method::POST, "/channels/7301/messages") => {
            let body = to_bytes(request.into_body(), 32_768).await.unwrap();
            state
                .lock()
                .unwrap()
                .messages
                .push(serde_json::from_slice(&body).unwrap());
            StatusCode::BAD_GATEWAY.into_response()
        }
        (&Method::GET, "/channels/7301/messages/7601" | "/channels/7301/messages/7602") => {
            let state = state.lock().unwrap();
            let body = &state.messages[0];
            let wrong = path.ends_with("7602");
            Json(json!({
                "id": if wrong { "7602" } else { "7601" }, "channel_id": BLESSING_CHANNEL,
                "author": user(if wrong { "93" } else { "91" }, !wrong), "content": body["content"],
                "timestamp": Timestamp::now().to_jiff().to_string(), "tts": false,
                "mention_everyone": false, "mentions": [], "mention_roles": [], "attachments": [],
                "embeds": body["embeds"], "pinned": false, "type": 0
            }))
            .into_response()
        }
        _ => (
            StatusCode::NOT_FOUND,
            Json(json!({"code": 0, "message": "Unexpected fixture route"})),
        )
            .into_response(),
    }
}

async fn wait_for(pool: &PgPool, query: &'static str) {
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let ready: bool = sqlx::query_scalar(query).fetch_one(pool).await.unwrap();
            if ready {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("worker checkpoint timed out: {query}"));
}

async fn pool(options: &PgConnectOptions) -> PgPool {
    PgPoolOptions::new()
        .max_connections(5)
        .connect_with(options.clone())
        .await
        .unwrap()
}

struct Services {
    discord: Arc<Mutex<DiscordFixture>>,
    cache: Cache,
    http: Http,
    connected: AtomicBool,
    economy: crate::integrations::providers::gaming_hub::PoeEconomy,
}

impl Services {
    async fn start() -> (Arc<Self>, tokio::task::JoinHandle<()>) {
        let discord = Arc::new(Mutex::new(DiscordFixture::default()));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let http = HttpBuilder::new("fixture-token")
            .proxy(format!("http://{}", listener.local_addr().unwrap()))
            .ratelimiter_disabled(true)
            .build();
        let router = Router::new()
            .fallback(discord_rest)
            .with_state(discord.clone());
        let server = tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });
        (
            Arc::new(Self {
                discord,
                cache: discord_cache(),
                http,
                connected: AtomicBool::new(false),
                economy: poe2_recurring::fixture_economy().await,
            }),
            server,
        )
    }

    fn worker(
        self: &Arc<Self>,
        pool: PgPool,
        mut stop: broadcast::Receiver<()>,
    ) -> tokio::task::JoinHandle<()> {
        let services = self.clone();
        tokio::spawn(async move {
            let adapters = Adapters {
                community: Some(CommunityDiscord::for_fixture(
                    &services.cache,
                    &services.http,
                    &services.connected,
                )),
                economy_online: true,
                economy_fixture: Some(&services.economy),
            };
            supervise(&pool, &mut stop, Duration::from_millis(25), &adapters).await;
        })
    }

    fn counts(&self) -> (usize, Vec<String>) {
        let state = self.discord.lock().unwrap();
        (state.messages.len(), state.deleted.clone())
    }
}

#[tokio::test]
#[ignore = "requires an isolated loopback PostgreSQL database named m02_runtime_fixture"]
async fn live_supervisor_recovers_scoped_community_and_economy() {
    let dsn = std::env::var("M02_RUNTIME_DATABASE_URL").expect("set the runtime fixture URL");
    let options: PgConnectOptions = dsn.parse().unwrap();
    assert_eq!(options.get_host(), "127.0.0.1");
    assert_eq!(options.get_socket(), None);
    assert_eq!(options.get_database(), Some("m02_runtime_fixture"));

    let first = pool(&options).await;
    let second = pool(&options).await;
    crate::storage::run_safe_migrations(&first).await.unwrap();
    let due: Timestamp = sqlx::query_scalar("SELECT clock_timestamp() - interval '90 seconds'")
        .fetch_one(&first)
        .await
        .unwrap();
    sqlx::raw_sql(
        r#"INSERT INTO guilds (guild_id) VALUES ('7101'), ('7102');
         INSERT INTO guild_module_settings (guild_id, module_id, enabled, config)
         VALUES ('7101', 'progression', TRUE, '{"voice_xp_per_minute": 10, "voice_affinity_enabled": true}'),
                ('7102', 'progression', TRUE, '{"voice_xp_per_minute": 10, "voice_affinity_enabled": true}');
         INSERT INTO voice_state_cache (guild_id, user_id, channel_id) VALUES ('7101','7991','8101');
         INSERT INTO temp_voice_creators (guild_id, channel_id) VALUES ('7101','8301'), ('7102','8302');
         INSERT INTO temp_voice_channels (guild_id, channel_id, creator_channel_id, owner_user_id, name, last_empty_at)
         VALUES ('7101','8101','8301','7711','Occupied fixture',clock_timestamp()-interval '2 hours'),
                ('7101','8102','8301','7711','Empty fixture',clock_timestamp()-interval '2 hours'),
                ('7102','8202','8302','7721','Foreign fixture',clock_timestamp()-interval '2 hours');
         INSERT INTO daily_blessing_config (guild_id, channel_id, local_time, timezone, enabled, settings)
         VALUES ('7101','7301','00:00','UTC',TRUE,'{"use_global_catalog":true}'),
                ('7102','7302','00:00','UTC',TRUE,'{"use_global_catalog":true}');
         INSERT INTO noctis_global_blessing_messages (legacy_id, body, enabled, times_sent, created_at)
         VALUES (41, 'Fixture blessing', TRUE, 0, clock_timestamp());"#,
    ).execute(&first).await.unwrap();
    for (index, kind) in RecurringKind::ALL.into_iter().enumerate() {
        sqlx::query(
            "INSERT INTO noctis_recurring_schedules (legacy_id, job_kind, initial_run_at, attempt_count, max_attempts, guild_id, modmail_days)
             VALUES ($1::BIGINT, $2, $3, 0, 3, $4, $5)",
        )
        .bind(index as i64 + 1).bind(kind.key()).bind(due)
        .bind((kind == RecurringKind::TempVoiceCleanup).then_some(GUILD))
        .bind((kind == RecurringKind::DataRetention).then_some(7_i32))
        .execute(&first).await.unwrap();
        if !kind.has_executor() || kind == RecurringKind::DataRetention {
            assert!(activate(&first, kind, false, None).await.is_err());
        }
    }
    assert!(
        activate(
            &first,
            RecurringKind::TempVoiceCleanup,
            false,
            Some(FOREIGN)
        )
        .await
        .is_err()
    );
    assert!(
        activate(&first, RecurringKind::DailyBlessing, false, None)
            .await
            .is_err()
    );

    let (services, http_server) = Services::start().await;
    let (stop, _) = broadcast::channel(1);
    let worker_a = services.worker(first.clone(), stop.subscribe());
    let worker_b = services.worker(second.clone(), stop.subscribe());
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert_eq!(services.counts(), (0, vec![]));
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM noctis_recurring_runtime")
            .fetch_one(&first)
            .await
            .unwrap(),
        0
    );

    let mut native = first.begin().await.unwrap();
    sqlx::query(
        "SELECT pg_advisory_xact_lock_shared(hashtextextended('noctis:takeover:voice_xp_tick:7101', 0))",
    )
    .execute(&mut *native)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO module_kv (guild_id, module_id, key, value, updated_at)
         VALUES ('7101','noctis_community','voice_minute','{}',clock_timestamp()+interval '1 minute')",
    ).execute(&mut *native).await.unwrap();
    let activation_pool = second.clone();
    let mut takeover = tokio::spawn(async move {
        activate(&activation_pool, RecurringKind::VoiceXp, false, Some(GUILD)).await
    });
    assert!(
        tokio::time::timeout(Duration::from_millis(80), &mut takeover)
            .await
            .is_err()
    );
    native.commit().await.unwrap();
    takeover.await.unwrap().unwrap();
    let row: (Timestamp, Option<Timestamp>) = sqlx::query_as(
        "SELECT next_run_at, retry_at FROM noctis_recurring_runtime WHERE job_kind='voice_xp_tick'",
    )
    .fetch_one(&second)
    .await
    .unwrap();
    assert_eq!(row.0, due);
    assert!(row.1.unwrap() > due);

    for kind in [
        RecurringKind::VoiceAffinity,
        RecurringKind::TempVoiceCleanup,
        RecurringKind::DailyBlessing,
    ] {
        activate(&first, kind, false, Some(GUILD)).await.unwrap();
        assert!(activate(&first, kind, false, Some(FOREIGN)).await.is_err());
    }
    activate(&first, RecurringKind::Poe2Economy, false, None)
        .await
        .unwrap();
    wait_for(&second, "SELECT completed_runs = 1 FROM noctis_recurring_runtime WHERE job_kind = 'poe2_economy_sync'").await;
    assert_eq!(services.counts(), (0, vec![]));
    let community_attempts: i64 = sqlx::query_scalar(
        "SELECT sum(failed_attempts)::BIGINT FROM noctis_recurring_runtime WHERE scope_guild_id = '7101'",
    ).fetch_one(&second).await.unwrap();
    assert_eq!(community_attempts, 0);

    // Advance only the test clock gate. The original occurrence deadline stays intact.
    sqlx::query("UPDATE noctis_recurring_runtime SET retry_at = clock_timestamp() WHERE job_kind IN ('voice_xp_tick','voice_affinity_tick')")
        .execute(&first).await.unwrap();
    services.connected.store(true, Ordering::SeqCst);
    wait_for(&second, "SELECT count(*) = 2 FROM noctis_recurring_runtime WHERE job_kind IN ('voice_xp_tick','voice_affinity_tick') AND completed_runs = 1").await;
    wait_for(&second, "SELECT paused AND completed_runs = 0 FROM noctis_recurring_runtime WHERE job_kind = 'daily_blessing'").await;
    wait_for(&second, "SELECT failed_attempts = 1 AND completed_runs = 0 FROM noctis_recurring_runtime WHERE job_kind = 'tempvoice_cleanup'").await;
    assert_eq!(services.counts(), (1, vec![EMPTY_ROOM.to_owned()]));

    stop.send(()).unwrap();
    worker_a.await.unwrap();
    worker_b.await.unwrap();
    first.close().await;
    let restarted = pool(&options).await;
    let (stop, _) = broadcast::channel(1);
    let worker_a = services.worker(restarted.clone(), stop.subscribe());
    let worker_b = services.worker(second.clone(), stop.subscribe());
    assert!(
        activate(&restarted, RecurringKind::DailyBlessing, true, Some(GUILD))
            .await
            .is_err()
    );
    assert!(
        settle_blessing(
            &restarted,
            &services.http,
            FOREIGN,
            MessageId::new(DELIVERED)
        )
        .await
        .is_err()
    );
    assert!(
        settle_blessing(&restarted, &services.http, GUILD, MessageId::new(7602))
            .await
            .is_err()
    );

    let (due_before_confirmation,): (Timestamp,) = sqlx::query_as(
        "SELECT next_run_at FROM noctis_recurring_runtime WHERE job_kind = 'daily_blessing'",
    )
    .fetch_one(&second)
    .await
    .unwrap();
    assert_eq!(due_before_confirmation, due);
    settle_blessing(&restarted, &services.http, GUILD, MessageId::new(DELIVERED))
        .await
        .unwrap();
    assert!(
        settle_blessing(&restarted, &services.http, GUILD, MessageId::new(DELIVERED))
            .await
            .is_err()
    );
    sqlx::query("UPDATE noctis_recurring_runtime SET retry_at = clock_timestamp() WHERE job_kind = 'tempvoice_cleanup'")
        .execute(&restarted).await.unwrap();
    wait_for(&second, "SELECT completed_runs = 1 FROM noctis_recurring_runtime WHERE job_kind = 'tempvoice_cleanup'").await;

    stop.send(()).unwrap();
    worker_a.await.unwrap();
    worker_b.await.unwrap();
    http_server.abort();
    assert_eq!(services.counts(), (1, vec![EMPTY_ROOM.to_owned()]));
    let xp: Vec<(String, String, i64)> = sqlx::query_as(
        "SELECT guild_id, user_id, voice_xp FROM member_xp_details ORDER BY guild_id, user_id",
    )
    .fetch_all(&second)
    .await
    .unwrap();
    assert_eq!(
        xp,
        [
            (GUILD.into(), "7711".into(), 10),
            (GUILD.into(), "7712".into(), 10)
        ]
    );
    let affinity: Vec<(String, i64)> =
        sqlx::query_as("SELECT guild_id, shared_seconds FROM voice_affinity")
            .fetch_all(&second)
            .await
            .unwrap();
    assert_eq!(affinity, [(GUILD.into(), 60)]);
    let rooms: Vec<String> =
        sqlx::query_scalar("SELECT channel_id FROM temp_voice_channels ORDER BY channel_id")
            .fetch_all(&second)
            .await
            .unwrap();
    assert_eq!(rooms, ["8101", "8202"]);
    let (deliveries, completed, exact_deadline, foreign_date): (i64, i64, bool, Option<String>) =
        sqlx::query_as("SELECT m.times_sent, r.completed_runs, r.next_run_at = p.next_run_at,
                       (SELECT settings->>'last_post_on' FROM daily_blessing_config WHERE guild_id='7102')
                       FROM noctis_global_blessing_messages m, noctis_recurring_runtime r,
                            noctis_blessing_pending_delivery p
                       WHERE m.legacy_id=41 AND r.job_kind='daily_blessing' AND p.sent_at IS NOT NULL")
        .fetch_one(&second).await.unwrap();
    assert_eq!(
        (deliveries, completed, exact_deadline, foreign_date),
        (1, 1, true, None)
    );
    let quotes: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM noctis_poe2_economy_quotes WHERE league_name = 'Fixture league'",
    )
    .fetch_one(&second)
    .await
    .unwrap();
    assert_eq!(quotes, 2);
    let runs: i64 =
        sqlx::query_scalar("SELECT sum(completed_runs)::BIGINT FROM noctis_recurring_runtime")
            .fetch_one(&second)
            .await
            .unwrap();
    assert_eq!(runs, 5);
}
