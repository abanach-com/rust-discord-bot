use super::*;
use jiff::SignedDuration;
use sqlx::{PgPool, postgres::PgConnectOptions};
use std::str::FromStr;

pub(super) async fn fixture() -> PgPool {
    let url =
        std::env::var("M05_RECURRING_DATABASE_URL").expect("set the M-05 recurring fixture URL");
    let options = PgConnectOptions::from_str(&url).unwrap();
    assert_eq!(options.get_host(), "127.0.0.1");
    assert_eq!(options.get_database(), Some("m05_recurring_fixture"));
    let pool = PgPool::connect_with(options).await.unwrap();
    sqlx::migrate!("./migrations").run(&pool).await.unwrap();
    pool
}

async fn voice_claim(
    db: &PgPool,
    job: &str,
    kind: VoiceTick,
    now: Timestamp,
    occupants: &noctis_xp::Occupants,
    commit: bool,
) -> bool {
    let mut tx = db.begin().await.unwrap();
    let claimed: Option<Timestamp> = sqlx::query_scalar(
        "SELECT next_run_at FROM noctis_recurring_runtime WHERE job_kind = $1 AND next_run_at <= $2
         FOR UPDATE SKIP LOCKED",
    )
    .bind(job)
    .bind(now)
    .fetch_optional(&mut *tx)
    .await
    .unwrap();
    if claimed.is_none() {
        return false;
    }
    apply_voice(&mut tx, kind, "5601", occupants).await.unwrap();
    apply_voice(&mut tx, kind, "5602", occupants).await.unwrap();
    if !commit {
        tx.rollback().await.unwrap();
        return false;
    }
    sqlx::query("UPDATE noctis_recurring_runtime SET next_run_at = $2, completed_runs = completed_runs + 1 WHERE job_kind = $1")
        .bind(job).bind(now.checked_add(SignedDuration::from_secs(60)).unwrap())
        .execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    true
}

#[tokio::test]
#[ignore = "requires isolated M05_RECURRING_DATABASE_URL"]
async fn voice_effects_are_separate_and_commit_with_the_claim() {
    let db = fixture().await;
    sqlx::raw_sql(
        "INSERT INTO guild_module_settings(guild_id, module_id, enabled, config)
         VALUES ('5601', 'progression', TRUE, '{\"voice_xp_per_minute\": 10, \"voice_affinity_enabled\": true}');
         INSERT INTO voice_state_cache(guild_id, user_id, channel_id)
         VALUES ('5601', '99', '42');
         INSERT INTO noctis_recurring_schedules(legacy_id, job_kind, initial_run_at, attempt_count, max_attempts)
         VALUES (151, 'voice_xp_tick', '2026-03-28T20:20:00Z', 0, 3),
                (152, 'voice_affinity_tick', '2026-03-28T20:20:00Z', 0, 3);
         INSERT INTO noctis_recurring_runtime(job_kind, next_run_at, scope_guild_id)
         SELECT job_kind, initial_run_at, '5601' FROM noctis_recurring_schedules
         WHERE job_kind IN ('voice_xp_tick', 'voice_affinity_tick');",
    )
    .execute(&db).await.unwrap();
    let occupants = noctis_xp::Occupants::from([
        ("42".into(), vec!["8".into(), "100".into()]),
        ("43".into(), vec!["10".into()]),
    ]);
    let now = "2026-03-28T20:21:30Z".parse().unwrap();
    assert!(!voice_claim(&db, "voice_xp_tick", VoiceTick::Xp, now, &occupants, false).await);
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM member_xp_details WHERE guild_id = '5601'"
        )
        .fetch_one(&db)
        .await
        .unwrap(),
        0
    );

    let other = fixture().await;
    let (a, b) = tokio::join!(
        voice_claim(&db, "voice_xp_tick", VoiceTick::Xp, now, &occupants, true),
        voice_claim(
            &other,
            "voice_xp_tick",
            VoiceTick::Xp,
            now,
            &occupants,
            true
        ),
    );
    assert_ne!(a, b);
    assert!(
        voice_claim(
            &db,
            "voice_affinity_tick",
            VoiceTick::Affinity,
            now,
            &occupants,
            true
        )
        .await
    );
    db.close().await;
    assert!(
        !voice_claim(
            &other,
            "voice_xp_tick",
            VoiceTick::Xp,
            now,
            &occupants,
            true
        )
        .await
    );
    assert!(
        !voice_claim(
            &other,
            "voice_affinity_tick",
            VoiceTick::Affinity,
            now,
            &occupants,
            true
        )
        .await
    );
    let xp: Vec<(String, i64, i64)> = sqlx::query_as(
        "SELECT user_id, voice_xp, voice_seconds FROM member_xp_details
         WHERE guild_id IN ('5601', '5602') ORDER BY user_id COLLATE \"C\"",
    )
    .fetch_all(&other)
    .await
    .unwrap();
    assert_eq!(
        xp,
        [
            ("10".into(), 10, 60),
            ("100".into(), 10, 60),
            ("8".into(), 10, 60)
        ]
    );
    let affinity: Vec<(String, String, i64)> = sqlx::query_as(
        "SELECT first_user_id, second_user_id, shared_seconds FROM voice_affinity
         WHERE guild_id IN ('5601', '5602')",
    )
    .fetch_all(&other)
    .await
    .unwrap();
    assert_eq!(affinity, [("100".into(), "8".into(), 60)]);
    assert!(!native_owns(&other, "voice_xp_tick", "5601").await.unwrap());
    assert!(
        !native_owns(&other, "voice_affinity_tick", "5601")
            .await
            .unwrap()
    );
}
