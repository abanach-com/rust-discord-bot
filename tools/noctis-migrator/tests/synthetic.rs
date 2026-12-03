use std::{
    env,
    net::IpAddr,
    process::{Command, Output},
};

use rusty_discord_bot::{
    integrations::credentials::CredentialCrypto,
    storage::{PostgresStore, Storage, run_safe_migrations},
};
use serde_json::Value;
use sqlx::{
    AssertSqlSafe, Connection, MySqlConnection, PgPool, mysql::MySqlConnectOptions,
    postgres::PgConnectOptions,
};
use uuid::Uuid;

const SOURCE_VARIABLE: &str = "NOCTIS_FIXTURE_MYSQL_URL";
const TARGET_VARIABLE: &str = "NOCTIS_FIXTURE_POSTGRES_URL";

#[tokio::test]
#[ignore = "requires disposable loopback MariaDB and PostgreSQL servers"]
async fn synthetic_mariadb_to_postgres_round_trip() {
    let source_base = local_fixture_url(SOURCE_VARIABLE, "mysql://");
    let target_base = local_fixture_url(TARGET_VARIABLE, "postgres://");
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
    let mut source = MySqlConnection::connect(&source_url)
        .await
        .expect("connect to synthetic MariaDB database");
    let target = PgPool::connect(&target_url)
        .await
        .expect("connect to synthetic PostgreSQL database");
    run_safe_migrations(&target)
        .await
        .expect("migrate synthetic PostgreSQL database");
    for statement in [
        include_str!("source_fixture.sql"),
        include_str!("active_source_fixture.sql"),
    ]
    .into_iter()
    .flat_map(|fixture| fixture.split(';'))
    .filter(|sql| !sql.trim().is_empty())
    {
        sqlx::query(AssertSqlSafe(statement))
            .execute(&mut source)
            .await
            .unwrap();
    }
    // Unmapped tables must still be visible to the reader. Only the test cases
    // exercise their data, so empty stand-ins suffice for the coverage guard.
    for line in include_str!("../source-coverage.csv").lines().skip(1) {
        let (table, _) = line.split_once(',').unwrap();
        let statement = format!(
            "CREATE TABLE IF NOT EXISTS `{table}` ( fixture_id INT PRIMARY KEY ) ENGINE=InnoDB"
        );
        sqlx::query(AssertSqlSafe(statement))
            .execute(&mut source)
            .await
            .unwrap();
    }

    let key = Uuid::new_v4().simple().to_string() + &Uuid::new_v4().simple().to_string();
    let run_with_urls = |arg: &str, source: &str, target: &str| {
        Command::new(env!("CARGO_BIN_EXE_noctis-migrator"))
            .arg(arg)
            .env("SOURCE_MYSQL_URL", source)
            .env("TARGET_DATABASE_URL", target)
            .env("INTEGRATION_CREDENTIAL_KEY", &key)
            .env("INTEGRATION_CREDENTIAL_ACTIVE_KEY_ID", "v1")
            .output()
    };
    let run = |arg| {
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

    // Resolve only the synthetic pending rows before testing a complete supported import.
    for statement in [
        "UPDATE scheduled_tasks SET completed_at = '2025-01-02 13:00:00' WHERE id = 1",
        "DELETE FROM pob_poe_oauth_tokens",
        "DELETE FROM tickets",
    ] {
        sqlx::query(statement).execute(&mut source).await.unwrap();
    }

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
    let reader_account = format!("'{reader}'@'{reader_host}'");
    sqlx::query(AssertSqlSafe(format!("CREATE USER {reader_account}")))
        .execute(&mut source)
        .await
        .expect("create the fixture reader for the client host");
    let (_, source_endpoint) = source_base.rsplit_once('@').expect("fixture endpoint");
    let restricted_source = format!("mysql://{reader}@{source_endpoint}/{db}");
    // If target connectivity is attempted first, it fails with a connection error.
    let unavailable_target = "postgres://fixture@127.0.0.1:1/m03_fixture";
    let probes = sqlx::query(AssertSqlSafe(format!(
        "GRANT SELECT ON {db}.scheduled_tasks TO {reader_account}"
    )))
    .execute(&mut source)
    .await
    .map(|_| {
        ["--apply", "--verify", "--dry-run"].map(|mode| {
            (
                mode,
                run_with_urls(mode, &restricted_source, unavailable_target),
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
            error.contains("pob_poe_oauth_tokens: source table visibility is unverifiable"),
            "{mode}: {error}"
        );
        assert!(!report.contains("absent"));
        assert!(!report.contains("validated"));
        assert_log_excludes_values(&error, &key);
    }

    assert!(!run("--verify").status.success());
    let apply = success(run("--apply"));
    assert!(apply.contains("member_xp_snapshots: 1001 rows imported and verified"));
    assert!(apply.contains("1038 destination rows written"));
    assert_eq!(count(&target, "noctis_etl_runs").await, 37);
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

    let active_user = "18446744073709551607";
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
    assert_eq!(roster, (vec!["18446744073709551605".into()], true, true));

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

    let repeat = success(run("--apply"));
    assert!(repeat.contains("0 destination rows written"));
    assert_eq!(count(&target, "noctis_etl_runs").await, 74);
    success(run("--verify"));
    assert_eq!(count(&target, "member_xp_snapshots").await, 1001);
    let again: String = sqlx::query_scalar("SELECT token FROM webhook_registry")
        .fetch_one(&target)
        .await
        .unwrap();
    assert_eq!(again, encrypted);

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
    let found: Option<String> = sqlx::query_scalar("SELECT name FROM guilds")
        .fetch_one(&target)
        .await
        .unwrap();
    assert_eq!(found, None);

    let store = Storage::Postgres(PostgresStore::new(target.clone()));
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
}

fn local_fixture_url(variable: &str, scheme: &str) -> String {
    let url = env::var(variable).unwrap_or_else(|_| panic!("missing {variable}"));
    let authority = url.strip_prefix(scheme).expect("fixture URL scheme");
    let (authority, database) = authority.split_once('/').expect("fixture URL path");
    let (_, host_and_port) = authority.rsplit_once('@').expect("fixture URL authority");
    assert!(
        host_and_port.starts_with("127.0.0.1:") && database == "m03_fixture",
        "fixture requires numeric loopback and the m03_fixture database"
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
