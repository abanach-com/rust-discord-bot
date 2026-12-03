use sqlx::postgres::PgConnectOptions;

use super::*;

const XP: RecurringKind = RecurringKind::MemberXpSnapshot;
const RETENTION: RecurringKind = RecurringKind::DataRetention;

async fn fixture_pool(options: &PgConnectOptions) -> PgPool {
    PgPoolOptions::new()
        .max_connections(2)
        .connect_with(options.clone())
        .await
        .unwrap()
}

async fn runtime(pool: &PgPool, kind: RecurringKind) -> (Timestamp, i64, i64, Option<Timestamp>) {
    sqlx::query_as(
        "SELECT next_run_at, completed_runs, failed_attempts, retry_at
         FROM public.noctis_recurring_runtime WHERE job_kind = $1",
    )
    .bind(kind.key())
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn count_snapshots(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM public.member_xp_snapshots")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "requires a disposable loopback PostgreSQL database named m02_recurring_fixture"]
async fn recurring_workers_preserve_schedule_across_failure_and_restart() {
    let url = std::env::var("M02_RECURRING_DATABASE_URL").expect("set the recurring fixture URL");
    let options: PgConnectOptions = url.parse().unwrap();
    assert_eq!(options.get_host(), "127.0.0.1");
    assert_eq!(options.get_socket(), None);
    assert_eq!(options.get_database(), Some("m02_recurring_fixture"));

    let first = fixture_pool(&options).await;
    let second = fixture_pool(&options).await;
    crate::storage::run_safe_migrations(&first).await.unwrap();
    let due: Timestamp = "2032-01-02T03:04:05.123456Z".parse().unwrap();
    for (index, kind) in RecurringKind::ALL.into_iter().enumerate() {
        let attempts = i64::from(kind == XP);
        sqlx::query(
            "INSERT INTO public.noctis_recurring_schedules
                (legacy_id, job_kind, initial_run_at, attempt_count, max_attempts)
             VALUES ($1::BIGINT, $2, $3, $4, 3)",
        )
        .bind(index as i64 + 1)
        .bind(kind.key())
        .bind(due)
        .bind(attempts)
        .execute(&first)
        .await
        .unwrap();
        assert_eq!(
            run_due_kind(&second, kind, due).await.unwrap(),
            if kind.has_executor() {
                RunOutcome::Idle
            } else {
                RunOutcome::Blocked
            }
        );
        if !kind.has_executor() {
            assert!(activate(&first, kind, false, None).await.is_err());
        }
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM public.noctis_recurring_runtime")
            .fetch_one(&second)
            .await
            .unwrap(),
        0
    );
    sqlx::query("INSERT INTO public.member_xp_details (guild_id, user_id, text_xp) VALUES ('101', '901', 42), ('102', '901', 24)")
        .execute(&first).await.unwrap();
    activate(&first, XP, false, None).await.unwrap();
    activate(&second, XP, false, None).await.unwrap();
    assert_eq!(runtime(&second, XP).await, (due, 0, 1, None));
    assert_eq!(
        run_due_kind(&second, XP, due - SignedDuration::from_secs(1))
            .await
            .unwrap(),
        RunOutcome::Idle
    );

    // Emulate process loss after writing the effect and before schedule settlement.
    let mut abandoned = first.begin().await.unwrap();
    let backend: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *abandoned)
        .await
        .unwrap();
    sqlx::query("SELECT 1 FROM public.noctis_recurring_runtime WHERE job_kind = 'member_xp_snapshot' FOR UPDATE")
        .execute(&mut *abandoned).await.unwrap();
    Storage::write_noctis_xp_snapshot(&mut abandoned, due)
        .await
        .unwrap();
    assert_eq!(
        run_due_kind(&second, XP, due).await.unwrap(),
        RunOutcome::Idle
    );
    assert_eq!(count_snapshots(&second).await, 0);
    assert!(
        sqlx::query_scalar::<_, bool>("SELECT pg_terminate_backend($1, 2000)")
            .bind(backend)
            .fetch_one(&second)
            .await
            .unwrap()
    );
    assert!(abandoned.commit().await.is_err());
    first.close().await;
    let restarted = fixture_pool(&options).await;
    assert_eq!(runtime(&restarted, XP).await, (due, 0, 1, None));

    sqlx::query(
        "ALTER TABLE public.member_xp_snapshots ADD CONSTRAINT fixture_failure CHECK (text_xp = 0)",
    )
    .execute(&restarted)
    .await
    .unwrap();
    let (a, b) = tokio::join!(
        run_due_kind(&restarted, XP, due),
        run_due_kind(&second, XP, due)
    );
    assert_eq!(
        [a.unwrap(), b.unwrap()]
            .iter()
            .filter(|o| **o == RunOutcome::RetryScheduled)
            .count(),
        1
    );
    let retry = due + SignedDuration::from_secs(60);
    assert_eq!(runtime(&second, XP).await, (due, 0, 2, Some(retry)));
    assert_eq!(
        run_due_kind(&restarted, XP, retry - SignedDuration::from_secs(1))
            .await
            .unwrap(),
        RunOutcome::Idle
    );
    assert_eq!(
        run_due_kind(&second, XP, retry).await.unwrap(),
        RunOutcome::Blocked
    );
    assert_eq!(runtime(&second, XP).await, (due, 0, 3, None));
    assert_eq!(count_snapshots(&second).await, 0);
    sqlx::query("ALTER TABLE public.member_xp_snapshots DROP CONSTRAINT fixture_failure")
        .execute(&restarted)
        .await
        .unwrap();
    assert_eq!(
        run_due_kind(&restarted, XP, retry).await.unwrap(),
        RunOutcome::Idle
    );

    activate(&restarted, XP, true, None).await.unwrap();
    let (a, b) = tokio::join!(
        run_due_kind(&restarted, XP, retry),
        run_due_kind(&second, XP, retry)
    );
    assert_eq!(
        [a.unwrap(), b.unwrap()]
            .iter()
            .filter(|o| **o == RunOutcome::Completed)
            .count(),
        1
    );
    activate(&second, XP, false, None).await.unwrap();
    assert_eq!(
        runtime(&second, XP).await,
        (retry + SignedDuration::from_secs(86_400), 1, 0, None)
    );
    assert_eq!(count_snapshots(&second).await, 2);
    let data: Vec<(String, i64)> = sqlx::query_as(
        "SELECT guild_id, text_xp FROM public.member_xp_snapshots
         WHERE snapshot_date = '2032-01-02' ORDER BY guild_id",
    )
    .fetch_all(&second)
    .await
    .unwrap();
    assert_eq!(data, vec![("101".into(), 42), ("102".into(), 24)]);

    test_retention(&restarted, &second, due).await;

    // Run the same poll loop as application startup with two independent pools.
    sqlx::query("UPDATE public.noctis_recurring_runtime SET next_run_at = clock_timestamp() WHERE job_kind = 'member_xp_snapshot'")
        .execute(&second).await.unwrap();
    let due_now = runtime(&second, XP).await.0;
    let (stop, _) = broadcast::channel(1);
    let first_worker = tokio::spawn(run_worker(
        Storage::postgres(restarted.clone()),
        stop.subscribe(),
    ));
    let second_worker = tokio::spawn(run_worker(
        Storage::postgres(second.clone()),
        stop.subscribe(),
    ));
    let (next, completed, _, _) = tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            let state = runtime(&second, XP).await;
            if state.1 == 2 {
                break state;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("supervised worker must reach the due snapshot");
    stop.send(()).unwrap();
    first_worker.await.unwrap();
    second_worker.await.unwrap();
    assert_eq!(completed, 2);
    assert!(next >= due_now + SignedDuration::from_secs(86_400));
    assert_eq!(count_snapshots(&second).await, 4);
}

async fn test_retention(first: &PgPool, second: &PgPool, due: Timestamp) {
    sqlx::query(
        "UPDATE public.noctis_recurring_schedules
         SET interval_seconds = 7200, batch_size = 1, modmail_days = 7
         WHERE job_kind = 'data_retention'",
    )
    .execute(first)
    .await
    .unwrap();
    let blocked = activate(first, RETENTION, false, None).await.unwrap_err();
    assert!(blocked.to_string().contains("modmail_days"));
    sqlx::query("UPDATE public.noctis_recurring_schedules SET modmail_days = NULL, archived_attachments_days = 7 WHERE job_kind = 'data_retention'")
        .execute(first).await.unwrap();
    let active_until = due + SignedDuration::from_secs(86_400);
    sqlx::raw_sql(
        "INSERT INTO public.guilds (guild_id) VALUES ('101'), ('102');
         CREATE FUNCTION fixture_reject_session_delete() RETURNS trigger LANGUAGE plpgsql
             AS $$ BEGIN RAISE EXCEPTION 'fixture rollback'; END $$;
         CREATE TRIGGER fixture_retention_failure BEFORE DELETE ON public.dashboard_sessions
         FOR EACH ROW EXECUTE FUNCTION fixture_reject_session_delete();",
    )
    .execute(first)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO public.noctis_unscoped_archive
            (message_id, author_user_id, content, created_at, expires_at)
         VALUES ('11', '901', 'enc:v1:fixture', $1, $1), ('12', '902', 'enc:v1:fixture', $1, $1),
                ('13', '903', 'enc:v1:fixture', $1, $2), ('14', '904', 'enc:v1:fixture', $1, NULL)",
    )
    .bind(due)
    .bind(active_until)
    .execute(first)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO public.archived_messages
            (guild_id, channel_id, message_id, author_user_id, created_at, expires_at)
         VALUES ('101', '201', '51', '901', $1, $2), ('102', '201', '52', '902', $1, $1)",
    )
    .bind(due)
    .bind(active_until)
    .execute(first)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO public.archived_attachments
            (guild_id, channel_id, message_id, author_user_id, attachment_id, filename, byte_size, expires_at)
         VALUES ('101', '201', '51', '901', '71', 'due.bin', 0, $1),
                ('101', '201', '51', '901', '72', 'retained.bin', 0, $2),
                ('102', '201', '52', '902', '73', 'parent-due.bin', 0, NULL)",
    )
    .bind(due).bind(active_until).execute(first).await.unwrap();
    sqlx::query(
        "INSERT INTO public.noctis_guild_message_cache
            (guild_id, channel_id, message_id, author_user_id, deleted, created_at, updated_at, expires_at)
         VALUES ('101', '201', '21', '901', FALSE, $1, $1, $1),
                ('102', '201', '21', '901', FALSE, $1, $1, $2)",
    )
    .bind(due).bind(active_until).execute(first).await.unwrap();
    sqlx::query(
        "INSERT INTO public.dashboard_sessions
            (session_hash, user_id, user_data, guilds_data, csrf_token, expires_at)
         VALUES ('fixture_session_a', '901', '{}', '[]', 'fixture_csrf', $1),
                ('fixture_session_b', '901', '{}', '[]', 'fixture_csrf', $2)",
    )
    .bind(due)
    .bind(active_until)
    .execute(first)
    .await
    .unwrap();
    activate(first, RETENTION, false, None).await.unwrap();
    assert_eq!(
        run_due_kind(first, RETENTION, due).await.unwrap(),
        RunOutcome::RetryScheduled
    );
    let retry = due + SignedDuration::from_secs(30);
    assert_eq!(runtime(second, RETENTION).await, (due, 0, 1, Some(retry)));
    let before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM public.archived_attachments")
        .fetch_one(second)
        .await
        .unwrap();
    assert_eq!(before, 3);
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM public.noctis_unscoped_archive")
        .fetch_one(second)
        .await
        .unwrap();
    assert_eq!(count, 4);
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM public.noctis_guild_message_cache")
        .fetch_one(second)
        .await
        .unwrap();
    assert_eq!(count, 2);
    sqlx::raw_sql(
        "DROP TRIGGER fixture_retention_failure ON public.dashboard_sessions;
         DROP FUNCTION fixture_reject_session_delete();",
    )
    .execute(first)
    .await
    .unwrap();
    let (a, b) = tokio::join!(
        run_due_kind(first, RETENTION, retry),
        run_due_kind(second, RETENTION, retry)
    );
    assert_eq!(
        [a.unwrap(), b.unwrap()]
            .iter()
            .filter(|o| **o == RunOutcome::Completed)
            .count(),
        1
    );
    let backlog = retry + SignedDuration::from_secs(3600);
    assert_eq!(runtime(second, RETENTION).await, (backlog, 1, 0, None));
    assert_eq!(
        run_due_kind(first, RETENTION, backlog).await.unwrap(),
        RunOutcome::Completed
    );
    let drained = backlog + SignedDuration::from_secs(3600);
    assert_eq!(
        run_due_kind(first, RETENTION, drained).await.unwrap(),
        RunOutcome::Completed
    );
    assert_eq!(
        runtime(second, RETENTION).await,
        (drained + SignedDuration::from_secs(7200), 3, 0, None)
    );
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT message_id FROM public.noctis_unscoped_archive ORDER BY message_id",
    )
    .fetch_all(second)
    .await
    .unwrap();
    assert_eq!(ids, ["13", "14"]);
    let guilds: Vec<String> =
        sqlx::query_scalar("SELECT guild_id FROM public.noctis_guild_message_cache")
            .fetch_all(second)
            .await
            .unwrap();
    assert_eq!(guilds, ["102"]);
    let retained_files: Vec<String> =
        sqlx::query_scalar("SELECT attachment_id FROM public.archived_attachments")
            .fetch_all(second)
            .await
            .unwrap();
    assert_eq!(retained_files, ["72"]);
    let sessions: Vec<String> =
        sqlx::query_scalar("SELECT session_hash FROM public.dashboard_sessions")
            .fetch_all(second)
            .await
            .unwrap();
    assert_eq!(sessions, ["fixture_session_b"]);
}
