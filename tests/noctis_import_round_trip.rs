use std::{
    env,
    ffi::OsStr,
    net::IpAddr,
    process::{Command, Output},
};

use rusty_discord_bot::{
    datetime::Timestamp,
    integrations::credentials::CredentialCrypto,
    session::{DashboardUser, SessionStore},
    storage::{PostgresStore, Storage, run_safe_migrations},
};
use serde_json::Value;
use sqlx::{
    AssertSqlSafe, ConnectOptions, Connection, MySqlConnection, PgPool, mysql::MySqlConnectOptions,
    postgres::PgConnectOptions,
};
use uuid::Uuid;

#[path = "../tools/noctis-migrator/tests/fixtures/archive_media.rs"]
mod archive_media;
#[path = "noctis/import_consumers.rs"]
mod import_consumers;
#[path = "../tools/noctis-migrator/tests/fixtures/member_links.rs"]
mod member_links;
#[path = "../tools/noctis-migrator/tests/fixtures/wiki.rs"]
mod wiki;

const SOURCE_VARIABLE: &str = "NOCTIS_FIXTURE_MYSQL_URL";
const TARGET_VARIABLE: &str = "NOCTIS_FIXTURE_POSTGRES_URL";

#[tokio::test]
#[ignore = "requires disposable loopback MariaDB and PostgreSQL servers"]
async fn synthetic_mariadb_to_postgres_round_trip() {
    let migrator = env::var_os("NOCTIS_FIXTURE_MIGRATOR_BIN")
        .expect("set NOCTIS_FIXTURE_MIGRATOR_BIN to the standalone migrator executable");
    let source_base = local_fixture_url(SOURCE_VARIABLE, "mysql://", "m03_fixture");
    let target_base = local_fixture_url(TARGET_VARIABLE, "postgres://", "m03_fixture");
    let db = format!("m03_{}", Uuid::new_v4().simple());
    let source_admin = format!("{source_base}/m03_fixture")
        .parse::<MySqlConnectOptions>()
        .unwrap();
    let target_admin = format!("{target_base}/m03_fixture")
        .parse::<PgConnectOptions>()
        .unwrap();

    let mut source = MySqlConnection::connect_with(&source_admin)
        .await
        .expect("connect fixture MariaDB");
    sqlx::query(AssertSqlSafe(format!("CREATE DATABASE {db}")))
        .execute(&mut source)
        .await
        .expect("create fixture MariaDB database");
    let target = PgPool::connect_with(target_admin)
        .await
        .expect("connect fixture PostgreSQL");
    sqlx::query(AssertSqlSafe(format!("CREATE DATABASE {db}")))
        .execute(&target)
        .await
        .expect("create fixture PostgreSQL database");
    target.close().await;

    let source_url = format!("{source_base}/{db}");
    let target_url = format!("{target_base}/{db}");
    let source_options = source_url
        .parse::<MySqlConnectOptions>()
        .expect("parse synthetic MariaDB database URL")
        .disable_statement_logging();
    let mut source = source_options
        .connect()
        .await
        .expect("connect to synthetic MariaDB database");
    let target = PgPool::connect(&target_url)
        .await
        .expect("connect to synthetic PostgreSQL database");
    run_safe_migrations(&target)
        .await
        .expect("migrate synthetic PostgreSQL database");
    seed_source(&mut source).await;

    let key = Uuid::new_v4().simple().to_string() + &Uuid::new_v4().simple().to_string();
    let archive_fixture = archive_media::ArchiveFixture::new();
    let run_with_urls = |arg: &str, source: &str, target: &str| {
        run_import(&migrator, &key, &archive_fixture, arg, source, target)
    };
    let run = |arg: &str| {
        run_with_urls(arg, &source_url, &target_url)
            .expect("run CLI with synthetic fixture configuration")
    };

    let dry_run = success(run("--dry-run"));
    assert!(dry_run.contains("member_xp_snapshots: 1001 rows validated"));
    for table in ["scheduled_tasks", "pob_poe_oauth_tokens", "tickets"] {
        assert!(dry_run.contains(&format!("{table}: 1 rows deferred")));
    }
    assert_log_excludes_values(&dry_run, &key);

    for mode in ["--apply", "--verify"] {
        let blocked = run(mode);
        assert!(!blocked.status.success());
        let error = String::from_utf8_lossy(&blocked.stderr);
        assert!(error.contains("source contains deferred rows"));
        assert_log_excludes_values(&error, &key);
        assert_log_excludes_values(&String::from_utf8_lossy(&blocked.stdout), &key);
    }
    assert_eq!(count(&target, "guilds").await, 0);
    assert_eq!(count(&target, "noctis_etl_runs").await, 0);
    assert_eq!(count(&target, "scheduled_jobs").await, 0);
    assert_eq!(count(&target, "ticket_transcripts").await, 0);
    assert_eq!(count(&target, "pob_poe_oauth_tokens").await, 0);

    complete_supported_source(&mut source).await;
    let xp_schedule = sqlx::query(
        "UPDATE scheduled_tasks SET attempt_count = 2 WHERE task_type = 'member_xp_snapshot'",
    )
    .execute(&mut source)
    .await
    .unwrap();
    assert_eq!(xp_schedule.rows_affected(), 1);

    sqlx::query(
        "INSERT INTO archived_messages
         (id, guild_id, channel_id, message_id, author_id, content, embeds, created_at)
         VALUES (4, 1101, 778, 883, 0, 'Synthetic archive without author', '[]', UTC_TIMESTAMP())",
    )
    .execute(&mut source)
    .await
    .unwrap();
    let unresolved = run("--apply");
    assert!(!unresolved.status.success());
    assert!(
        String::from_utf8_lossy(&unresolved.stdout).contains("archived_messages: 1 rows deferred")
    );
    assert_eq!(count(&target, "noctis_unscoped_archive").await, 0);
    sqlx::query("DELETE FROM archived_messages WHERE id = 4")
        .execute(&mut source)
        .await
        .unwrap();

    sqlx::query(
        "INSERT INTO message_cache (channel_id, message_id, content_preview, deleted, created_at, updated_at)
         VALUES (778, 887, 'Unattributed synthetic preview', 0, UTC_TIMESTAMP(), UTC_TIMESTAMP())",
    )
    .execute(&mut source)
    .await
    .unwrap();
    let unresolved = run("--apply");
    assert!(!unresolved.status.success());
    assert!(String::from_utf8_lossy(&unresolved.stdout).contains("message_cache: 1 rows deferred"));
    assert_eq!(count(&target, "noctis_guild_message_cache").await, 0);
    sqlx::query("DELETE FROM message_cache WHERE message_id = 887")
        .execute(&mut source)
        .await
        .unwrap();

    let empty = success(run("--dry-run"));
    assert!(empty.contains("member_xp_snapshots: 1001 rows validated"));
    assert!(!empty.contains("rows deferred"));

    sqlx::query("INSERT INTO autoroles (fixture_id) VALUES (1)")
        .execute(&mut source)
        .await
        .unwrap();
    for arg in ["--apply", "--verify"] {
        let blocked = run(arg);
        assert!(!blocked.status.success());
        assert!(
            String::from_utf8_lossy(&blocked.stdout)
                .contains("autoroles: deferred table contains rows")
        );
    }
    assert_eq!(count(&target, "guilds").await, 0);
    sqlx::query("DELETE FROM autoroles")
        .execute(&mut source)
        .await
        .unwrap();
    sqlx::query("CREATE TABLE new_source_table (id INT) ENGINE=InnoDB")
        .execute(&mut source)
        .await
        .unwrap();
    let blocked = run("--apply");
    assert!(!blocked.status.success());
    assert!(String::from_utf8_lossy(&blocked.stdout).contains("1 unreviewed source tables"));
    sqlx::query("DROP TABLE new_source_table")
        .execute(&mut source)
        .await
        .unwrap();

    // The server can see a bridge address instead of the loopback in the URL.
    let reader_host: String = sqlx::query_scalar("SELECT SUBSTRING_INDEX(USER(), '@', -1)")
        .fetch_one(&mut source)
        .await
        .expect("read the client host from the fixture session");
    assert!(
        reader_host.parse::<IpAddr>().is_ok()
            || (!reader_host.is_empty()
                && reader_host
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.'))),
        "fixture reader needs a literal client host"
    );
    let reader = format!("m03_reader_{}", Uuid::new_v4().simple());
    let reader_password = Uuid::new_v4().simple().to_string();
    let restricted_source = source_options
        .username(&reader)
        .password(&reader_password)
        .to_url_lossy();
    let reader_account = format!("'{reader}'@'{reader_host}'");
    let create_reader = format!("CREATE USER {reader_account} IDENTIFIED BY '{reader_password}'");
    let created = sqlx::query(AssertSqlSafe(create_reader))
        .execute(&mut source)
        .await;
    assert!(
        created.is_ok(),
        "create the fixture reader for the client host"
    );
    // If target connectivity is attempted first, it fails with a connection error.
    let unavailable_target = "postgres://fixture@127.0.0.1:1/m03_fixture";
    sqlx::query(AssertSqlSafe(format!(
        "GRANT SELECT ON {db}.archived_messages TO {reader_account}"
    )))
    .execute(&mut source)
    .await
    .expect("grant fixture archive count access");
    sqlx::query(AssertSqlSafe(format!(
        "GRANT SELECT ON {db}.message_cache TO {reader_account}"
    )))
    .execute(&mut source)
    .await
    .expect("grant fixture message preview count access");
    sqlx::query(AssertSqlSafe(format!(
        "GRANT SELECT ON {db}.archived_attachments TO {reader_account}"
    )))
    .execute(&mut source)
    .await
    .expect("grant fixture attachment scope access");
    let probes = sqlx::query(AssertSqlSafe(format!(
        "GRANT SELECT ON {db}.scheduled_tasks TO {reader_account}"
    )))
    .execute(&mut source)
    .await
    .map(|_| {
        ["--apply", "--verify", "--dry-run"].map(|mode| {
            (
                mode,
                run_with_urls(mode, restricted_source.as_str(), unavailable_target),
            )
        })
    });
    sqlx::query(AssertSqlSafe(format!("DROP USER {reader_account}")))
        .execute(&mut source)
        .await
        .expect("drop the fixture reader for the client host");
    for (mode, rejected) in probes.expect("grant the fixture reader scheduled task access") {
        let rejected = rejected.expect("run CLI with the fixture reader");
        assert!(!rejected.status.success());
        let error = String::from_utf8_lossy(&rejected.stderr);
        let report = String::from_utf8_lossy(&rejected.stdout);
        assert!(
            !error.contains(&reader_password) && !report.contains(&reader_password),
            "{mode} printed the fixture password"
        );
        assert!(
            error.contains("pob_poe_oauth_tokens: source table visibility is unverifiable"),
            "{mode}: {error}"
        );
        assert!(!report.contains("absent"));
        assert!(!report.contains("validated"));
        assert_log_excludes_values(&error, &key);
    }

    assert!(!run("--verify").status.success());
    archive_fixture.assert_failed_replays(&target, &run).await;
    wiki::check_rejection(&mut source, &target, &run).await;
    member_links::check_rejection(&mut source, &target, &run).await;
    let apply = success(run("--apply"));
    assert!(apply.contains("member_xp_snapshots: 1001 rows imported and verified"));
    assert!(apply.contains("1117 destination rows written"));
    assert!(apply.contains(
        "archive payloads: 2 verified, 1 differ from Discord's declared length, 2 updated"
    ));
    assert!(apply.contains("3 messages with replies or embeds, 1 fully represented, 1 unresolved replies, 1 unverified embeds"));
    assert_eq!(count(&target, "noctis_etl_runs").await, 70);
    archive_fixture.assert_checksums(&target).await;
    wiki::check_replay(&target, &run).await;
    let imported_link_ids = member_links::imported_ids(&target).await;
    assert_log_excludes_values(&apply, &key);
    assert_eq!(count(&target, "member_xp_snapshots").await, 1001);
    assert_eq!(count(&target, "member_xp_details").await, 1);

    let guild_id = u64::MAX.to_string();
    let user_id = (u64::MAX - 1).to_string();
    let hook_id = (u64::MAX - 2).to_string();
    let guild: (Option<String>, Option<String>, String, Option<i16>, bool) = sqlx::query_as(
        "SELECT name, command_prefix, locale, premium_tier,
                created_at = '2025-01-01T10:11:12Z'::timestamptz FROM guilds WHERE guild_id = $1",
    )
    .bind(&guild_id)
    .fetch_one(&target)
    .await
    .unwrap();
    assert_eq!(guild, (None, None, "en-US".to_owned(), Some(2), true));

    let progress: (i64, i32, i64, bool) = sqlx::query_as(
        "SELECT xp, level, messages, last_xp_at = '2025-01-02T12:34:56Z'::timestamptz
         FROM member_progress WHERE guild_id = $1 AND user_id = $2",
    )
    .bind(&guild_id)
    .bind(&user_id)
    .fetch_one(&target)
    .await
    .unwrap();
    assert_eq!(progress, (20, 2, 9, true));
    let snapshots_without_level: i64 =
        sqlx::query_scalar("SELECT count(*) FROM member_xp_snapshots WHERE level IS NULL")
            .fetch_one(&target)
            .await
            .unwrap();
    assert_eq!(snapshots_without_level, 1001);
    assert_eq!(count(&target, "noctis_pending_jobs").await, 0);
    assert_eq!(count(&target, "scheduled_jobs").await, 0);
    let gateway_table: bool =
        sqlx::query_scalar("SELECT to_regclass('public.discord_gateway_events') IS NOT NULL")
            .fetch_one(&target)
            .await
            .unwrap();
    assert!(!gateway_table);

    assert!(
        sqlx::query_scalar::<_, bool>("SELECT remove_previous FROM level_rewards WHERE level = 7",)
            .fetch_one(&target)
            .await
            .unwrap()
    );
    let affinity: (String, i64, bool) = sqlx::query_as(
        "SELECT first_user_id, shared_seconds, updated_at IS NULL FROM voice_affinity",
    )
    .fetch_one(&target)
    .await
    .unwrap();
    assert_eq!(affinity, (user_id.clone(), 321, true));
    let last_posted: (bool, String, String) = sqlx::query_as(
        "SELECT local_time = '21:37:00'::time, timezone, settings->>'last_post_on'
         FROM daily_blessing_config",
    )
    .fetch_one(&target)
    .await
    .unwrap();
    assert_eq!(
        last_posted,
        (true, "Europe/Warsaw".into(), "2025-01-02".into())
    );
    let game: (i64, Value, bool) = sqlx::query_as(
        "SELECT legacy_id, settings->'tags', created_at = '2025-01-02 12:34:56.123456+00'
         FROM arpg_games WHERE game_key = 'fixture-game'",
    )
    .fetch_one(&target)
    .await
    .unwrap();
    assert_eq!(game, (41, serde_json::json!(["test"]), true));
    let season_and_sample: (bool, i64) = sqlx::query_as(
        "SELECT s.starts_at = '2025-01-02 12:34:56.000002+00', p.player_count
         FROM arpg_seasons s JOIN arpg_steam_player_samples p USING (game_key)",
    )
    .fetch_one(&target)
    .await
    .unwrap();
    assert_eq!(season_and_sample, (true, 738));

    let active_user = "2109";
    let balances: (i64, i64, i64, i64, bool, bool) = sqlx::query_as(
        "SELECT p.xp, p.coins, b.balance, p.reputation, p.last_daily_at IS NOT NULL,
                p.noctis_reputation_updated_at = p.updated_at
         FROM member_progress p JOIN economy_bank_balances b USING (guild_id, user_id)
         WHERE p.user_id = $1",
    )
    .bind(active_user)
    .fetch_one(&target)
    .await
    .unwrap();
    assert_eq!(balances, (0, 130, 800, 6, true, true));

    let roster: (Vec<String>, bool, bool) = sqlx::query_as(
        "SELECT m.role_ids, r.permissions IS NULL, r.managed IS NULL
         FROM guild_roster_members m JOIN guild_roster_member_roles mr USING (guild_id, user_id)
         JOIN guild_roster_roles r USING (guild_id, role_id) WHERE m.user_id = $1",
    )
    .bind(active_user)
    .fetch_one(&target)
    .await
    .unwrap();
    assert_eq!(roster, (vec!["2111".into()], true, true));

    let voice: (String, i64, String, String, bool) = sqlx::query_as(
        "SELECT c.config->>'default_name', (c.config->>'default_user_limit')::BIGINT, p.name,
                r.privacy_mode, r.owner_user_id = p.user_id
         FROM temp_voice_creators c
         JOIN temp_voice_user_profiles p
              ON p.guild_id = c.guild_id AND p.legacy_creator_channel_id = c.channel_id
         JOIN temp_voice_channels r
              ON r.guild_id = c.guild_id AND r.creator_channel_id = c.channel_id",
    )
    .fetch_one(&target)
    .await
    .unwrap();
    assert_eq!(
        voice,
        (
            "Room {user}".into(),
            4,
            "Fixture profile".into(),
            "locked".into(),
            true
        )
    );

    let lfg: (String, bool, bool) = sqlx::query_as(
        "SELECT r.activity, r.closed_at IS NOT NULL, r.channel_id IS NULL
         FROM carry_lfg_requests r JOIN carry_lfg_claims c
           ON c.guild_id = r.guild_id AND c.request_id = r.legacy_id",
    )
    .fetch_one(&target)
    .await
    .unwrap();
    assert_eq!(lfg, ("Fixture campaign".into(), true, true));

    let steam: (String, bool, bool) = sqlx::query_as(
        "SELECT a.decimal_average::TEXT, m.last_sampled_at IS NULL, r.recorded_at IS NULL
         FROM arpg_steam_player_aggregates a
         JOIN arpg_steam_league_memory m USING (game_key)
         JOIN arpg_steam_player_records r USING (game_key)",
    )
    .fetch_one(&target)
    .await
    .unwrap();
    assert_eq!(steam, ("145.20".into(), true, true));
    let currency: (i64, f64, Value) =
        sqlx::query_as("SELECT value_exalt, change_7d, config FROM poe2_currencies")
            .fetch_one(&target)
            .await
            .unwrap();
    assert_eq!(
        currency,
        (-4, -0.125, serde_json::json!({"fixture": [1, true]}))
    );

    let (encrypted, creator, name): (String, String, String) =
        sqlx::query_as("SELECT token, created_by_user_id, name FROM webhook_registry")
            .fetch_one(&target)
            .await
            .unwrap();
    assert_eq!(creator, user_id);
    assert_eq!(name, "Fixture webhook name");
    assert!(CredentialCrypto::is_encrypted(&encrypted));
    let crypto = CredentialCrypto::from_hex_key("v1", &key).unwrap();
    assert_eq!(
        crypto
            .decrypt_field(&guild_id, "webhook_registry", &hook_id, "token", &encrypted)
            .unwrap(),
        "fixture-webhook"
    );

    let monitor_ready: bool = sqlx::query_scalar(
        "SELECT NOT EXISTS (SELECT 1 FROM arpg_network_monitors WHERE enabled)
           AND EXISTS (SELECT 1 FROM arpg_network_monitors WHERE legacy_enabled
                      AND settings->>'game_key' = 'fixture-game' AND include_terms = ARRAY['season']
                      AND max_posts_per_poll = 2)
           AND EXISTS (SELECT 1 FROM arpg_network_sources WHERE legacy_id = 71 AND source_key = 'steam_news')
           AND (SELECT COUNT(*) FROM arpg_monitor_source_cursors WHERE source_id = 71 AND monitor_id = 62) = 1
           AND NOT EXISTS (SELECT 1 FROM arpg_monitor_source_cursors WHERE monitor_id = 61)
           AND EXISTS (SELECT 1 FROM noctis_network_sources WHERE monitor_id = 61 AND initialized_at IS NOT NULL)
           AND (SELECT COUNT(*) FROM arpg_monitor_seen_items) = 4
           AND (SELECT COUNT(*) FROM arpg_monitor_seen_items WHERE item_key =
                (SELECT item_key FROM noctis_network_item_history WHERE legacy_id = 81)) = 2
           AND EXISTS (SELECT 1 FROM noctis_network_item_history WHERE state = 'delivering')
           AND NOT EXISTS (SELECT 1 FROM arpg_network_items)",
    ).fetch_one(&target).await.unwrap();
    assert!(monitor_ready);
    assert_eq!(count(&target, "noctis_unscoped_archive").await, 2);
    let normalized_log_state: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM logging_member_state
                        WHERE state = '{"nick":"Synthetic nickname","roles":["301","302"]}'::jsonb)
           AND EXISTS (SELECT 1 FROM logging_role_state
                       WHERE state->>'permissions' = '4096' AND NOT state ? 'managed')
           AND EXISTS (SELECT 1 FROM logging_channel_state
                       WHERE state->>'parent_id' = '301' AND NOT state ? 'permission_overwrites')
           AND EXISTS (SELECT 1 FROM logging_guild_state
                       WHERE state->>'verification_level' = '2' AND NOT state ? 'owner_id')"#,
    )
    .fetch_one(&target)
    .await
    .unwrap();
    assert!(normalized_log_state);
    let archive_envelope: String =
        sqlx::query_scalar("SELECT content FROM noctis_unscoped_archive WHERE message_id = '880'")
            .fetch_one(&target)
            .await
            .unwrap();
    assert!(CredentialCrypto::is_encrypted(&archive_envelope));

    let global_envelope: String =
        sqlx::query_scalar("SELECT share_token FROM noctis_global_pob_builds WHERE legacy_id = 1")
            .fetch_one(&target)
            .await
            .unwrap();
    assert!(CredentialCrypto::is_encrypted(&global_envelope));

    let repeat = success(run("--apply"));
    assert!(repeat.contains("0 destination rows written"));
    assert_eq!(count(&target, "noctis_etl_runs").await, 140);
    assert_eq!(member_links::imported_ids(&target).await, imported_link_ids);
    assert!(repeat.contains("2 verified, 1 differ from Discord's declared length, 0 updated"));
    archive_fixture.assert_checksums(&target).await;
    success(run("--verify"));
    assert_eq!(count(&target, "member_xp_snapshots").await, 1001);
    let again: String = sqlx::query_scalar("SELECT token FROM webhook_registry")
        .fetch_one(&target)
        .await
        .unwrap();
    assert_eq!(again, encrypted);
    let global_again: String =
        sqlx::query_scalar("SELECT share_token FROM noctis_global_pob_builds WHERE legacy_id = 1")
            .fetch_one(&target)
            .await
            .unwrap();
    assert_eq!(global_again, global_envelope);
    let archive_again: String =
        sqlx::query_scalar("SELECT content FROM noctis_unscoped_archive WHERE message_id = '880'")
            .fetch_one(&target)
            .await
            .unwrap();
    assert_eq!(archive_again, archive_envelope);

    sqlx::query("UPDATE member_xp_snapshots SET voice_xp = 99 WHERE snapshot_date = '2022-01-01'")
        .execute(&target)
        .await
        .unwrap();
    let verify_failure = run("--verify");
    assert!(!verify_failure.status.success());
    assert!(String::from_utf8_lossy(&verify_failure.stderr).contains("table checksum mismatch"));
    success(run("--apply"));

    sqlx::query("UPDATE guilds SET name = 'Synthetic changed'")
        .execute(&mut source)
        .await
        .unwrap();
    sqlx::query("UPDATE webhook_registry SET token = ''")
        .execute(&mut source)
        .await
        .unwrap();
    let rejected = run("--apply");
    assert!(!rejected.status.success());
    let error = String::from_utf8_lossy(&rejected.stderr);
    assert!(error.contains("invalid field token"));
    assert_log_excludes_values(&error, &key);
    let updated_guilds: i64 =
        sqlx::query_scalar("SELECT count(*) FROM guilds WHERE name IS NOT NULL")
            .fetch_one(&target)
            .await
            .unwrap();
    assert_eq!(updated_guilds, 0);

    let store = Storage::Postgres(PostgresStore::new(target.clone()));
    archive_media::assert_archive_privacy(&store, &target, &guild_id).await;
    let rejected = run("--apply");
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("import is sealed"));
    assert_xp_snapshot_handoff(&store, &target, &target_url).await;
    let tiers = store
        .list_noctis_poe2_tiers("fixture-category")
        .await
        .unwrap();
    assert_eq!(tiers.len(), 1);
    assert_eq!(
        (tiers[0].required_ilvl, tiers[0].weight, tiers[0].value_min),
        (25, 16, -1)
    );
    let quotes = store
        .list_noctis_poe2_quotes("fixture-league")
        .await
        .unwrap();
    assert_eq!(quotes[0].currency_id, "market-only-id");
    assert_eq!(
        quotes[0].divine.to_bits(),
        0.12345678901234568_f64.to_bits()
    );
    assert_eq!(quotes[0].change7d, None);
    assert_eq!(quotes[1].change7d, Some(-7.625));
    let rejected = run("--apply");
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("import is sealed"));

    let export = store
        .export_noctis_user_data(&guild_id, &user_id)
        .await
        .unwrap();
    assert_eq!(export["member_xp_snapshots"].len(), 1001);
    assert_eq!(
        export["member_xp_snapshots"][0]["snapshot_date"],
        "2022-01-01"
    );
    assert!(export["member_xp_snapshots"][0]["level"].is_null());
    assert_eq!(export["webhook_registry"].len(), 1);
    assert!(export["webhook_registry"][0].get("token").is_none());
    assert_eq!(export["voice_affinity"].len(), 1);
    assert!(export["voice_affinity"][0].get("second_user_id").is_none());
    assert_eq!(export["welcome_recruitment_messages"].len(), 1);
    assert!(
        store
            .export_noctis_user_data("999999999999999999", &user_id)
            .await
            .unwrap()["member_xp_snapshots"]
            .is_empty()
    );
    let other_guild = "999999999999999999";
    sqlx::query(
        "INSERT INTO welcome_recruitment_messages (guild_id, user_id, message_id, channel_id)
         VALUES ($1, $2, '999999999999999997', '999999999999999998')",
    )
    .bind(other_guild)
    .bind(&user_id)
    .execute(&target)
    .await
    .unwrap();

    let erased = store
        .erase_guild_user_data(&guild_id, &user_id)
        .await
        .unwrap();
    assert!(erased.progression_erased);
    assert_eq!(erased.related_records_erased, 1005);
    assert_eq!(count(&target, "member_xp_snapshots").await, 0);
    assert_eq!(count(&target, "voice_affinity").await, 0);
    assert!(
        store
            .export_noctis_user_data(&guild_id, &user_id)
            .await
            .unwrap()["welcome_recruitment_messages"]
            .is_empty()
    );
    assert_eq!(
        store
            .export_noctis_user_data(other_guild, &user_id)
            .await
            .unwrap()["welcome_recruitment_messages"]
            .len(),
        1
    );
    let (remaining_token, creator): (String, Option<String>) =
        sqlx::query_as("SELECT token, created_by_user_id FROM webhook_registry")
            .fetch_one(&target)
            .await
            .unwrap();
    assert_eq!(remaining_token, encrypted);
    assert_eq!(creator, None);

    let active_export = store
        .export_noctis_user_data(&guild_id, active_user)
        .await
        .unwrap();
    assert_eq!(active_export["guild_roster_member_roles"].len(), 1);
    assert_eq!(active_export["temp_voice_interface_messages"].len(), 1);
    assert_eq!(active_export["reputation_events"].len(), 1);
    assert!(
        active_export["reputation_events"][0]
            .get("reason")
            .is_none()
    );
    assert_eq!(
        active_export["carry_lfg_requests"][0]["activity"],
        "Fixture campaign"
    );
    store
        .erase_guild_user_data(&guild_id, active_user)
        .await
        .unwrap();
    assert_eq!(count(&target, "guild_roster_member_roles").await, 0);
    assert_eq!(count(&target, "carry_lfg_claims").await, 0);
    assert_eq!(count(&target, "temp_voice_user_profiles").await, 0);
    assert_eq!(count(&target, "economy_bank_balances").await, 0);
    assert_eq!(count(&target, "reputation_events").await, 0);
    assert!(
        sqlx::query_scalar::<_, bool>(
            "SELECT posted_by_user_id IS NULL FROM temp_voice_interface_messages"
        )
        .fetch_one(&target)
        .await
        .unwrap()
    );
    assert_eq!(count(&target, "guild_roster_roles").await, 1);

    assert_reference_reads(&store, &target, &guild_id).await;
    wiki::check_erasure(&store, &target, &guild_id).await;
    member_links::check_reader_and_erasure(&store, &target, &guild_id).await;
    assert_global_account_access(&store, &crypto, &target).await;
    // The test operator deactivates the committed schedule so this probe also
    // exercises the independent GDPR seal.
    sqlx::query("DELETE FROM noctis_recurring_runtime")
        .execute(&target)
        .await
        .unwrap();
    let rejected = run("--apply");
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("import is sealed"));
}

async fn assert_xp_snapshot_handoff(store: &Storage, target: &PgPool, target_url: &str) {
    const KIND: &str = "member_xp_snapshot";
    const ATTESTATION: &str = "--legacy-scheduler-stopped";
    let (due, attempts, max_attempts): (Timestamp, i64, i64) = sqlx::query_as(
        "SELECT initial_run_at, attempt_count, max_attempts FROM noctis_recurring_schedules
         WHERE job_kind = 'member_xp_snapshot'",
    )
    .fetch_one(target)
    .await
    .unwrap();
    assert_eq!(due, "2032-01-02T03:04:05Z".parse::<Timestamp>().unwrap());
    assert_eq!((attempts, max_attempts), (2, 5));
    assert_eq!(count(target, "noctis_recurring_schedules").await, 10);
    let params: (i32, i32, Option<String>) = sqlx::query_as(
        "SELECT age_seconds, batch_size, guild_id FROM noctis_recurring_schedules
         WHERE job_kind = 'tempvoice_cleanup'",
    )
    .fetch_one(target)
    .await
    .unwrap();
    assert_eq!(params, (601, 29, None));

    let operator_dir = tempfile::tempdir().unwrap();
    // The binary loads dotenv before dispatching CLI commands. Keep it in the fixture.
    std::fs::write(operator_dir.path().join(".env"), "").unwrap();
    let operator = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_rusty-discord-bot"))
            .arg("--noctis-recurring")
            .args(args)
            .current_dir(operator_dir.path())
            .env_clear()
            .env("DATABASE_URL", target_url)
            .output()
            .expect("run the Noctis recurring operator CLI")
    };
    let assert_status = |state: &str, next: Option<Timestamp>, failures: i64, completed: i64| {
        let output = success(operator(&["status"]));
        let rows: Vec<_> = output
            .lines()
            .filter(|line| line.starts_with("member_xp_snapshot "))
            .collect();
        let next = next.map_or_else(|| "-".to_owned(), |timestamp| timestamp.to_string());
        let expected = format!(
            "{KIND} {state} guild=- initial={due} next={next} retry=- attempts={failures}/{max_attempts} completed={completed} readiness=ready"
        );
        assert_eq!(rows, [expected.as_str()]);
    };
    let assert_requires_attestation = |verb| {
        let denied = operator(&[verb, KIND]);
        assert_eq!(denied.status.code(), Some(1));
        let error = String::from_utf8_lossy(&denied.stderr);
        assert!(error.contains(ATTESTATION), "{error}");
    };

    assert_status("staged", None, attempts, 0);
    assert_requires_attestation("activate");
    assert_status("staged", None, attempts, 0);
    assert_eq!(count(target, "noctis_recurring_runtime").await, 0);
    assert!(!store.run_due_noctis_xp_snapshot(due).await.unwrap());

    success(operator(&["activate", KIND, ATTESTATION]));
    assert_status("active", Some(due), attempts, 0);
    let before = due - jiff::SignedDuration::from_secs(1);
    assert!(!store.run_due_noctis_xp_snapshot(before).await.unwrap());
    success(operator(&["pause", KIND]));
    assert_status("paused", Some(due), attempts, 0);
    assert_requires_attestation("resume");
    assert_status("paused", Some(due), attempts, 0);

    // Reconnect as a second worker while paused to check that the pause survives restart.
    let worker_pool = PgPool::connect(target_url).await.unwrap();
    let worker = Storage::Postgres(PostgresStore::new(worker_pool.clone()));
    assert!(!worker.run_due_noctis_xp_snapshot(due).await.unwrap());
    assert_eq!(count(target, "member_xp_snapshots").await, 1001);
    success(operator(&["resume", KIND, ATTESTATION]));
    assert_status("active", Some(due), 0, 0);
    let (a, b) = tokio::join!(
        store.run_due_noctis_xp_snapshot(due),
        worker.run_due_noctis_xp_snapshot(due)
    );
    assert_ne!(a.unwrap(), b.unwrap());
    worker_pool.close().await;

    let restarted = Storage::Postgres(PostgresStore::new(
        PgPool::connect(target_url).await.unwrap(),
    ));
    assert!(!restarted.run_due_noctis_xp_snapshot(due).await.unwrap());
    let next = due + jiff::SignedDuration::from_secs(86400);
    assert_status("active", Some(next), 0, 1);
    let runtime: (i64, Timestamp) = sqlx::query_as(
        "SELECT completed_runs, next_run_at FROM noctis_recurring_runtime WHERE job_kind = 'member_xp_snapshot'",
    )
    .fetch_one(target)
    .await
    .unwrap();
    assert_eq!(runtime, (1, next));
    assert_eq!(count(target, "member_xp_snapshots").await, 1002);
    let captured: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM member_xp_snapshots s JOIN member_xp_details d USING (guild_id, user_id)
         WHERE s.snapshot_date = DATE '2032-01-02'
           AND (s.text_xp, s.voice_xp, s.level, s.message_count, s.voice_seconds)
               IS NOT DISTINCT FROM (d.text_xp, d.voice_xp, d.level, d.message_count, d.voice_seconds)",
    )
    .fetch_one(target)
    .await
    .unwrap();
    assert_eq!(captured, 1);
    // Keep the remaining guild privacy scenarios on their original fixture baseline.
    sqlx::query("DELETE FROM member_xp_snapshots WHERE snapshot_date = '2032-01-02'")
        .execute(target)
        .await
        .unwrap();
}

async fn assert_reference_reads(store: &Storage, target: &PgPool, guild_id: &str) {
    let history = store
        .list_noctis_poe2_meta_history("fixture-league")
        .await
        .unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].total, 7);
    assert_eq!(history[0].shares.as_ref().unwrap().0["fixture"], 52.125);
    assert!(history[1].shares.is_none());
    let groups = store.list_noctis_poe2_exclusions().await.unwrap();
    assert_eq!(groups[0].patterns, ["+# to Sample A", "+# to Sample B"]);
    let recipes = store.list_noctis_poe2_system_recipes().await.unwrap();
    assert_eq!(recipes[0].recipe["steps"][0]["action"], "Sample action");
    let build = store
        .get_noctis_reconstructed_build("fixture-build")
        .await
        .unwrap()
        .unwrap();
    assert!(
        build
            .build_min
            .unwrap()
            .starts_with(r#"{"author":"Fixture author","ascendancy":"fixture""#)
    );
    assert!(build.pob_export.is_none());
    let games = store.list_noctis_community_games().await.unwrap();
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].slug, "fixture-show");
    assert_eq!(
        store
            .get_noctis_archive_backfill(guild_id)
            .await
            .unwrap()
            .unwrap()
            .messages_archived,
        42
    );
    assert_eq!(count(target, "message_backfill_status").await, 0);
    assert_eq!(count(target, "noctis_guild_message_cache").await, 1);
    let cms: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM cms_site_settings s WHERE s.guild_id = $1
                       AND s.branding->>'portal_title' = 'Fixture portal'
                       AND s.branding->'theme'->>'accent' = 'example')
           AND EXISTS (SELECT 1 FROM cms_taxonomies c JOIN cms_taxonomies p
                       ON c.guild_id = p.guild_id AND c.parent_id = p.legacy_id
                       WHERE c.guild_id = $1 AND c.slug = 'fixture-child' AND p.slug = 'fixture-parent')",
    ).bind(guild_id).fetch_one(target).await.unwrap();
    assert!(cms);
    let retention: bool = sqlx::query_scalar(
        "SELECT expires_at - created_at = interval '7 days' FROM archived_messages WHERE message_id = '886'",
    ).fetch_one(target).await.unwrap();
    assert!(retention);

    let export = store
        .export_noctis_user_data(guild_id, "1111")
        .await
        .unwrap();
    assert_eq!(export["archived_messages"].len(), 1);
    assert_eq!(export["noctis_guild_message_cache"].len(), 1);
    assert!(export["archived_messages"][0].get("content").is_none());
    assert!(
        export["noctis_guild_message_cache"][0]
            .get("content_preview")
            .is_none()
    );
    let denied = store
        .export_noctis_user_data(guild_id, "1112")
        .await
        .unwrap();
    assert!(denied["noctis_guild_message_cache"].is_empty());
    assert!(denied["archived_messages"].is_empty());

    sqlx::query("UPDATE noctis_guild_message_cache SET expires_at = NOW() - interval '1 second'")
        .execute(target)
        .await
        .unwrap();
    let expired = store
        .export_noctis_user_data(guild_id, "1111")
        .await
        .unwrap();
    assert!(expired["noctis_guild_message_cache"].is_empty());
    assert_eq!(store.expire_noctis_message_previews().await.unwrap(), 1);
    store.erase_guild_user_data(guild_id, "1111").await.unwrap();
    assert!(
        !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM archived_messages WHERE message_id = '886')",
        )
        .fetch_one(target)
        .await
        .unwrap()
    );
    let editor: Option<String> =
        sqlx::query_scalar("SELECT updated_by_user_id FROM cms_site_settings")
            .fetch_one(target)
            .await
            .unwrap();
    assert!(editor.is_none());
    assert_eq!(count(target, "noctis_unscoped_archive").await, 2);
}

async fn assert_global_account_access(store: &Storage, crypto: &CredentialCrypto, target: &PgPool) {
    let sessions = SessionStore::memory();
    let owner = "1111";
    let other = "1112";
    for (session, user_id) in [
        ("fixture-owner-session", owner),
        ("fixture-other-session", other),
    ] {
        sessions
            .save_session(
                session,
                DashboardUser {
                    id: user_id.to_owned(),
                    username: "Synthetic only".to_owned(),
                    global_name: None,
                    avatar: None,
                },
                Vec::new(), // The subject is absent from every guild.
                "fixture-csrf".to_owned(),
                Timestamp::now() + jiff::SignedDuration::from_secs(60),
                None,
            )
            .await
            .unwrap();
    }
    let private_archive = store
        .export_noctis_unscoped_archive(&sessions, "fixture-owner-session", crypto)
        .await
        .unwrap();
    assert_eq!(private_archive.len(), 1);
    assert_eq!(private_archive[0].content, "Synthetic archive owner");
    assert_eq!(
        private_archive[0].expires_at.unwrap() - private_archive[0].created_at,
        jiff::SignedDuration::from_secs(7 * 86400)
    );
    let other_archive = store
        .export_noctis_unscoped_archive(&sessions, "fixture-other-session", crypto)
        .await
        .unwrap();
    assert_eq!(other_archive.len(), 1);
    assert_eq!(other_archive[0].content, "Synthetic archive second author");
    assert!(
        store
            .export_noctis_unscoped_archive(&sessions, "invalid-session", crypto)
            .await
            .is_err()
    );
    let private_share = "a".repeat(32);
    let public_share = "b".repeat(32);
    assert!(
        store
            .read_public_noctis_pob_build(&private_share)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        store
            .read_public_noctis_pob_build(&public_share)
            .await
            .unwrap()
            .unwrap()
            .build_code,
        "synthetic-public-code"
    );
    assert!(
        store
            .read_owned_noctis_pob_build(&sessions, "fixture-other-session", 1)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        store
            .read_owned_noctis_pob_build(&sessions, "fixture-owner-session", 1)
            .await
            .unwrap()
            .unwrap()
            .title,
        "Fixture private"
    );
    assert!(
        store
            .restore_noctis_pob_share_token(&sessions, "fixture-other-session", 1, crypto)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        store
            .restore_noctis_pob_share_token(&sessions, "fixture-owner-session", 1, crypto)
            .await
            .unwrap()
            .as_deref(),
        Some(private_share.as_str())
    );
    let mismatched_key = CredentialCrypto::generate_ephemeral();
    assert!(
        store
            .restore_noctis_pob_share_token(&sessions, "fixture-owner-session", 1, &mismatched_key)
            .await
            .is_err()
    );
    assert!(
        store
            .export_noctis_global_user_data(&sessions, "unknown-session")
            .await
            .is_err()
    );
    sqlx::query("UPDATE noctis_global_pob_builds SET visibility = 'private' WHERE legacy_id = 2")
        .execute(target)
        .await
        .unwrap();
    let narrowed = store
        .export_noctis_global_user_data(&sessions, "fixture-owner-session")
        .await
        .unwrap();
    assert_eq!(narrowed["noctis_global_pob_builds"].len(), 1);
    assert_eq!(narrowed["noctis_global_pob_versions"].len(), 1);
    sqlx::query("UPDATE noctis_global_pob_builds SET visibility = 'public' WHERE legacy_id = 2")
        .execute(target)
        .await
        .unwrap();
    let export = store
        .export_noctis_global_user_data(&sessions, "fixture-owner-session")
        .await
        .unwrap();
    assert_eq!(export["noctis_global_users"].len(), 1);
    assert_eq!(
        export["noctis_global_blessing_recipients"][0]["times_blessed"],
        8
    );
    assert_eq!(
        export["noctis_global_pob_storage"][0]["history_bytes"],
        u64::MAX
    );
    assert!(
        export["noctis_global_pob_builds"][0]
            .get("share_token")
            .is_none()
    );
    assert!(
        store
            .erase_noctis_global_user_data(&sessions, "fixture-owner-session", "wrong")
            .await
            .is_err()
    );
    assert_eq!(count(target, "noctis_global_pob_builds").await, 2);
    assert!(
        store
            .erase_noctis_global_user_data(&sessions, "fixture-owner-session", "fixture-csrf")
            .await
            .unwrap()
            >= 4
    );
    let after = store
        .export_noctis_global_user_data(&sessions, "fixture-owner-session")
        .await
        .unwrap();
    assert!(after.values().all(Vec::is_empty));
    assert_eq!(count(target, "noctis_unscoped_archive").await, 1);
    sqlx::query("UPDATE noctis_unscoped_archive SET expires_at = NOW() - interval '1 second'")
        .execute(target)
        .await
        .unwrap();
    assert!(
        store
            .export_noctis_unscoped_archive(&sessions, "fixture-other-session", crypto)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(store.expire_noctis_unscoped_archive().await.unwrap(), 1);

    assert_eq!(count(target, "noctis_global_pob_builds").await, 1);
    assert_eq!(count(target, "noctis_global_pob_versions").await, 1);
    let attribution_cleared: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM noctis_global_pob_builds b JOIN noctis_global_pob_versions v
          ON v.legacy_id = b.current_version_id
          WHERE b.legacy_id = 2 AND b.forked_from_user_id IS NULL AND b.parent_build_id IS NULL
          AND v.author_id IS NULL AND v.note = '')",
    )
    .fetch_one(target)
    .await
    .unwrap();
    assert!(attribution_cleared);
    assert!(
        store
            .read_public_noctis_pob_build(&public_share)
            .await
            .unwrap()
            .is_some()
    );
}

async fn seed_source(source: &mut MySqlConnection) {
    for statement in [
        include_str!("../tools/noctis-migrator/tests/source_fixture.sql"),
        include_str!("../tools/noctis-migrator/tests/active_source_fixture.sql"),
        include_str!("../tools/noctis-migrator/tests/global_source_fixture.sql"),
        include_str!("../tools/noctis-migrator/tests/poe2_source_fixture.sql"),
        include_str!("../tools/noctis-migrator/tests/network_source_fixture.sql"),
        include_str!("../tools/noctis-migrator/tests/logging_source_fixture.sql"),
        include_str!("../tools/noctis-migrator/tests/reference_source_fixture.sql"),
        include_str!("../tools/noctis-migrator/tests/archive_source_fixture.sql"),
    ]
    .into_iter()
    .flat_map(|fixture| fixture.split(';'))
    .filter(|sql| !sql.trim().is_empty())
    {
        sqlx::query(AssertSqlSafe(statement))
            .execute(&mut *source)
            .await
            .unwrap();
    }
    // Unmapped tables must still be visible to the reader. Only the test cases
    // exercise their data, so empty stand-ins suffice for the coverage guard.
    for line in include_str!("../tools/noctis-migrator/source-coverage.csv")
        .lines()
        .skip(1)
    {
        let (table, _) = line.split_once(',').unwrap();
        let statement = format!(
            "CREATE TABLE IF NOT EXISTS `{table}` ( fixture_id INT PRIMARY KEY ) ENGINE=InnoDB"
        );
        sqlx::query(AssertSqlSafe(statement))
            .execute(&mut *source)
            .await
            .unwrap();
    }
}

async fn complete_supported_source(source: &mut MySqlConnection) {
    // Resolve only the synthetic pending rows before testing a complete supported import.
    for statement in [
        "UPDATE scheduled_tasks SET completed_at = '2025-01-02 13:00:00' WHERE id = 1",
        "DELETE FROM pob_poe_oauth_tokens",
        "DELETE FROM tickets",
    ] {
        sqlx::query(statement).execute(&mut *source).await.unwrap();
    }
}

fn run_import(
    migrator: &OsStr,
    key: &str,
    archive_fixture: &archive_media::ArchiveFixture,
    arg: &str,
    source: &str,
    target: &str,
) -> std::io::Result<Output> {
    Command::new(migrator)
        .arg(arg)
        .env("SOURCE_MYSQL_URL", source)
        .env("TARGET_DATABASE_URL", target)
        .env("INTEGRATION_CREDENTIAL_KEY", key)
        .env("INTEGRATION_CREDENTIAL_ACTIVE_KEY_ID", "v1")
        .env("NOCTIS_ARCHIVE_MEDIA_ROOT", &archive_fixture.root)
        .env("NOCTIS_ARCHIVE_MEDIA_MANIFEST", &archive_fixture.manifest)
        .output()
}

fn local_fixture_url(variable: &str, scheme: &str, expected_database: &str) -> String {
    let url = env::var(variable).unwrap_or_else(|_| panic!("missing {variable}"));
    let authority = url.strip_prefix(scheme).expect("fixture URL scheme");
    let (authority, database) = authority.split_once('/').expect("fixture URL path");
    let (_, host_and_port) = authority.rsplit_once('@').expect("fixture URL authority");
    let port = host_and_port
        .strip_prefix("127.0.0.1:")
        .and_then(|port| port.parse::<u16>().ok());
    assert!(
        port.is_some_and(|port| port != 0) && database == expected_database,
        "fixture requires numeric loopback and the {expected_database} database"
    );
    format!("{scheme}{authority}")
}

async fn count(pool: &PgPool, table: &str) -> i64 {
    sqlx::query_scalar(AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
        .fetch_one(pool)
        .await
        .unwrap()
}

#[track_caller]
fn success(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn assert_log_excludes_values(log: &str, key: &str) {
    for value in [
        key,
        "fixture-webhook",
        "fixture-reference",
        "fixture-notification",
        "fixture-private-reputation-reason",
        "Synthetic changed",
    ] {
        assert!(!log.contains(value), "log contains private fixture values");
    }
}
