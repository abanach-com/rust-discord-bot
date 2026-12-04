use std::{process::Output, sync::Arc};

use reqwest::{Client, Method, StatusCode};
use rusty_discord_bot::{
    AppState,
    config::Config,
    datetime::{Timestamp, days},
    session::{DashboardGuild, DashboardUser},
    storage::Storage,
    web::{WebState, auth::LoginRateLimiter, build_router},
};
use serde_json::{Value, json};
use sqlx::{MySqlConnection, PgPool};
use uuid::Uuid;

const OWNER: &str = "2111";
const PEER: &str = "2112";
const VIEWER: &str = "2113";
const OTHER_GUILD: &str = "1102";
const ACCOUNT: &str = "FixtureAtlas#1234";
const ACCOUNT_URL: &str = "https://www.pathofexile.com/account/view-profile/FixtureAtlas%231234";
const NINJA_URL: &str = "https://poe.ninja/profile/FixtureAtlas-1234";

pub(super) async fn check_rejection(
    source: &mut MySqlConnection,
    target: &PgPool,
    run: &impl Fn(&str) -> Output,
) {
    sqlx::query(
        "INSERT INTO member_links VALUES
          (CAST(-1 AS UNSIGNED), 2111, 'poe_account', 'FixtureAtlas#1234', 'Fixture label', ?, 0, '2025-01-03 14:00:00'),
          (CAST(-1 AS UNSIGNED), 2111, 'poe_ninja', 'FixtureAtlas-1234', 'Fixture label', ?, 0, '2025-01-03 14:00:00'),
          (1102, 2111, 'poe_account', 'FixtureAtlas#1234', 'Fixture label', ?, 0, '2025-01-04 14:00:00')",
    )
    .bind(ACCOUNT_URL)
    .bind(NINJA_URL)
    .bind(ACCOUNT_URL)
    .execute(&mut *source)
    .await
    .unwrap();

    for (mutation, restore, error) in [
        (
            "UPDATE member_links SET verified = 1 WHERE provider = 'poe_ninja'",
            "UPDATE member_links SET verified = 0 WHERE provider = 'poe_ninja'",
            "member link needs verification evidence",
        ),
        (
            "INSERT INTO member_links SELECT guild_id, 2112, provider, external_id,
                    external_name, url, verified, updated_at
             FROM member_links WHERE provider = 'poe_account' AND guild_id <> 1102",
            "DELETE FROM member_links WHERE user_id = 2112",
            "source member profile is attributed to multiple users",
        ),
    ] {
        sqlx::query(mutation).execute(&mut *source).await.unwrap();
        reject(run("--dry-run"), error);
        reject(run("--apply"), error);
        check_rollback(target, 0).await;
        sqlx::query(restore).execute(&mut *source).await.unwrap();
    }

    let guild = u64::MAX.to_string();
    for (user, subject, error) in [
        (OWNER, "ProtectedFixture", "table row count mismatch"),
        (PEER, ACCOUNT, "target batch upsert failed"),
    ] {
        let id = native_profile(target, &guild, user, subject).await;
        reject(run("--apply"), error);
        check_rollback(target, 1).await;
        let preserved: (String, String, Value, Option<String>) = sqlx::query_as(
            "SELECT discord_user_id, provider_subject, attributes, synced_role_id
             FROM linked_accounts WHERE id = $1 AND guild_id = $2",
        )
        .bind(id)
        .bind(&guild)
        .fetch_one(target)
        .await
        .unwrap();
        assert_eq!(
            preserved,
            (
                user.into(),
                subject.into(),
                json!({"verified":true}),
                Some("711".into())
            )
        );
        sqlx::query("DELETE FROM linked_accounts WHERE id = $1")
            .bind(id)
            .execute(target)
            .await
            .unwrap();
    }

    native_profile(target, &guild, PEER, "ProtectedFixture").await;
    sqlx::query(
        "INSERT INTO linked_accounts (id, guild_id, discord_user_id, provider, provider_subject, attributes)
         VALUES (gen_random_uuid(), $1, $2, 'steam', 'fixture-steam', '{\"noctis_member_link\":true}')",
    )
    .bind(&guild)
    .bind(OWNER)
    .execute(target)
    .await
    .unwrap();
    let dry = super::success(run("--dry-run"));
    assert!(dry.contains("linked_accounts: 3 rows validated"));
}

async fn native_profile(target: &PgPool, guild: &str, user: &str, subject: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO linked_accounts (id, guild_id, discord_user_id, provider, provider_subject, attributes, synced_role_id)
         VALUES (gen_random_uuid(), $1, $2, 'poe_account', $3, '{\"verified\":true}'::jsonb, '711')
         RETURNING id",
    )
    .bind(guild)
    .bind(user)
    .bind(subject)
    .fetch_one(target)
    .await
    .unwrap()
}

async fn check_rollback(target: &PgPool, native_count: i64) {
    assert_eq!(super::count(target, "linked_accounts").await, native_count);
    for table in ["guilds", "knowledge_pages", "noctis_etl_runs"] {
        assert_eq!(super::count(target, table).await, 0, "{table}");
    }
}

fn reject(output: Output, expected: &str) {
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains(expected), "{error}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    for private in [ACCOUNT, NINJA_URL, ACCOUNT_URL, "Fixture label"] {
        assert!(!error.contains(private) && !stdout.contains(private));
    }
}

pub(super) async fn imported_ids(target: &PgPool) -> Vec<Uuid> {
    let ids = sqlx::query_scalar(
        "SELECT id FROM linked_accounts WHERE discord_user_id = $1
           AND attributes @> '{\"self_reported\":true,\"verified\":false,\"noctis_member_link\":true}'
           AND synced_role_id IS NULL
           AND verified_at = CASE WHEN guild_id = '1102' THEN '2025-01-04T14:00:00Z'::timestamptz
                              ELSE '2025-01-03T14:00:00Z'::timestamptz END
         ORDER BY guild_id, provider",
    )
    .bind(OWNER)
    .fetch_all(target)
    .await
    .unwrap();
    assert_eq!(ids.len(), 3);
    ids
}

pub(super) async fn check_reader_and_erasure(store: &Storage, target: &PgPool, guild: &str) {
    let mut app = AppState::bootstrap(offline_config()).await.unwrap();
    app.storage = store.clone();
    for (session, user, membership) in [
        ("fixture-owner-main", OWNER, guild),
        ("fixture-owner-other", OWNER, OTHER_GUILD),
        ("fixture-peer", PEER, guild),
        ("fixture-viewer", VIEWER, guild),
    ] {
        app.sessions
            .save_session(
                session,
                DashboardUser {
                    id: user.into(),
                    username: "Synthetic member".into(),
                    avatar: None,
                    global_name: None,
                },
                vec![DashboardGuild {
                    id: membership.into(),
                    name: "Synthetic server".into(),
                    icon: None,
                    owner: false,
                    permissions: "0".into(),
                }],
                "fixture-csrf".into(),
                Timestamp::now() + days(1),
                None,
            )
            .await
            .unwrap();
    }
    let state = WebState::new(app, Arc::new(LoginRateLimiter::new()), Arc::default());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(listener, build_router(state)).await.unwrap();
    });
    let client = Client::builder().no_proxy().build().unwrap();
    let request = |method, guild: &str, suffix: &str, session| {
        client
            .request(
                method,
                format!("{base}/api/guilds/{guild}/poe/links{suffix}"),
            )
            .header("cookie", format!("rusty_discord_bot_session={session}"))
            .header("x-csrf-token", "fixture-csrf")
    };
    for (session, scoped_guild, expected) in [
        (
            "fixture-owner-main",
            guild,
            json!([
                {"provider":"poe_account","subject":ACCOUNT,"url":ACCOUNT_URL,"verified":false},
                {"provider":"poe_ninja","subject":NINJA_URL,"url":NINJA_URL,"verified":false}
            ]),
        ),
        (
            "fixture-owner-other",
            OTHER_GUILD,
            json!([{"provider":"poe_account","subject":ACCOUNT,"url":ACCOUNT_URL,"verified":false}]),
        ),
        ("fixture-viewer", guild, json!([])),
    ] {
        let body: Value = request(Method::GET, scoped_guild, "", session)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(body, expected);
    }
    let cross_guild = request(Method::GET, OTHER_GUILD, "", "fixture-owner-main")
        .send()
        .await
        .unwrap();
    assert_eq!(cross_guild.status(), StatusCode::FORBIDDEN);
    for (session, subject) in [("fixture-peer", "NewFixture"), ("fixture-viewer", ACCOUNT)] {
        let conflict = request(Method::PUT, guild, "/poe_account", session)
            .json(&json!({"value":subject}))
            .send()
            .await
            .unwrap();
        assert_eq!(conflict.status(), StatusCode::CONFLICT);
    }

    let exported = store.export_noctis_user_data(guild, OWNER).await.unwrap();
    assert_eq!(
        exported["linked_accounts"],
        [
            json!({"provider":"poe_account","provider_subject":ACCOUNT}),
            json!({"provider":"poe_ninja","provider_subject":NINJA_URL})
        ]
    );
    store.erase_guild_user_data(guild, OWNER).await.unwrap();
    let deleted: Value = request(Method::GET, guild, "", "fixture-owner-main")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(deleted, json!([]));
    let other = store
        .export_noctis_user_data(OTHER_GUILD, OWNER)
        .await
        .unwrap();
    assert_eq!(
        other["linked_accounts"],
        [json!({"provider":"poe_account","provider_subject":ACCOUNT})]
    );
    assert_eq!(super::count(target, "linked_accounts").await, 3);
    let protected = store
        .get_linked_account(guild, PEER, "poe_account")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(protected.provider_subject, "ProtectedFixture");
    assert_eq!(protected.synced_role_id.as_deref(), Some("711"));
    server.abort();
}

fn offline_config() -> Config {
    Config {
        discord_token: String::new(),
        discord_application_id: 1,
        discord_client_id: "1".into(),
        discord_client_secret: String::new(),
        discord_oauth_redirect_url: "http://127.0.0.1/callback".into(),
        discord_dev_guild_id: None,
        dashboard_bind: "127.0.0.1:0".parse().unwrap(),
        dashboard_public_url: "http://127.0.0.1".into(),
        database_url: None,
        scripts_dir: std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts"),
        session_cookie_secure: false,
        session_ttl_seconds: 86_400,
        lua_memory_limit_bytes: 4 * 1024 * 1024,
        lua_instruction_limit: 200_000,
        lua_hook_granularity: 100,
        lua_max_parallel: 4,
        lua_max_per_guild: 2,
        lua_command_timeout_ms: 3000,
        music_allowed_hosts: Default::default(),
        trusted_proxies: Default::default(),
        offline_mode: true,
        discord_api_base_url: "http://127.0.0.1:1".into(),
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
    }
}
