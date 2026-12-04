use super::*;

#[tokio::test]
#[ignore = "requires fresh loopback databases provisioned by tests/noctis-m05-import-consumers.sh"]
async fn prepare_imported_m05_consumer_fixture() {
    const SOURCE_DB: &str = "m05_import_source";
    const TARGET_DB: &str = "m05_monitor_fixture";
    let migrator =
        env::var_os("NOCTIS_FIXTURE_MIGRATOR_BIN").expect("set the standalone migrator executable");
    let source_url = format!(
        "{}/{SOURCE_DB}",
        local_fixture_url(SOURCE_VARIABLE, "mysql://", SOURCE_DB)
    );
    let target_url = format!(
        "{}/{TARGET_DB}",
        local_fixture_url("M05_MONITOR_DATABASE_URL", "postgres://", TARGET_DB)
    );
    let source_options = source_url
        .parse::<MySqlConnectOptions>()
        .unwrap()
        .disable_statement_logging();
    let target_options = target_url
        .parse::<PgConnectOptions>()
        .unwrap()
        .disable_statement_logging();
    let mut source = source_options.connect().await.unwrap();
    let target = PgPool::connect_with(target_options).await.unwrap();
    let source_tables: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.tables WHERE table_schema = DATABASE()",
    )
    .fetch_one(&mut source)
    .await
    .unwrap();
    let target_tables: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.tables WHERE table_schema = 'public'",
    )
    .fetch_one(&target)
    .await
    .unwrap();
    assert_eq!(
        (source_tables, target_tables),
        (0, 0),
        "start with fresh fixture databases"
    );

    run_safe_migrations(&target).await.unwrap();
    seed_source(&mut source).await;
    complete_supported_source(&mut source).await;
    source.close().await.unwrap();

    let archive_fixture = archive_media::ArchiveFixture::new();
    let key = Uuid::new_v4().simple().to_string() + &Uuid::new_v4().simple().to_string();
    let run = |arg| {
        let output = success(
            run_import(
                &migrator,
                &key,
                &archive_fixture,
                arg,
                &source_url,
                &target_url,
            )
            .unwrap(),
        );
        assert_log_excludes_values(&output, &key);
        output
    };

    let dry_run = run("--dry-run");
    assert!(
        dry_run
            .lines()
            .any(|line| line == "arpg_network_monitors: 2 rows validated")
    );
    assert_eq!(count(&target, "noctis_etl_runs").await, 0);
    let first = run("--apply");
    let repeat = run("--apply");
    for (report, expected) in [(first, 1104), (repeat, 0)] {
        let expected = format!("{expected} destination rows written (excluding the run audit)");
        assert!(report.lines().any(|line| line == expected), "{report}");
        println!("{expected}");
    }
    let verified = run("--verify");
    for entry in [
        "arpg_network_monitors: 2 rows verified",
        "noctis_network_item_history: 4 rows verified",
        "arpg_steam_discord_monitors: 1 rows verified",
        "temp_voice_channels: 1 rows verified",
    ] {
        assert!(
            verified.lines().any(|line| line == entry),
            "missing {entry}: {verified}"
        );
    }
    assert_eq!(count(&target, "temp_voice_acl_reconciliation").await, 0);
    assert_eq!(count(&target, "module_kv").await, 0);
}
