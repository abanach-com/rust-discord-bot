use super::*;

#[test]
fn next_civil_deadline_changes_with_warsaw_dst() {
    let config = Schedule {
        guild_id: "5621".into(),
        channel_id: "61".into(),
        local_time: jiff_sqlx::Time::from("21:37".parse::<jiff::civil::Time>().unwrap()),
        timezone: "Europe/Warsaw".into(),
    };
    let (_, today, next) = calendar(&config, "2026-03-28T20:38:00Z".parse().unwrap()).unwrap();
    assert_eq!(today, "2026-03-28T20:37:00Z".parse().unwrap());
    assert_eq!(next, "2026-03-29T19:37:00Z".parse().unwrap());
    let (_, _, next) = calendar(&config, "2026-10-24T20:38:00Z".parse().unwrap()).unwrap();
    assert_eq!(next, "2026-10-25T20:37:00Z".parse().unwrap());
}

#[tokio::test]
#[ignore = "requires isolated M05_RECURRING_DATABASE_URL"]
async fn blessing_reserves_once_and_reconciles_across_a_day_and_reconnect() {
    let db = super::super::tests::fixture().await;
    sqlx::raw_sql(
        "INSERT INTO daily_blessing_config(guild_id, channel_id, local_time, timezone, settings)
         VALUES ('5621', '61', '21:37', 'Europe/Warsaw', '{\"use_global_catalog\":true,\"last_post_on\":\"2026-03-28\"}');
         INSERT INTO noctis_global_blessing_messages(legacy_id, body, enabled, times_sent, last_sent_at, created_at)
         VALUES (161, 'Old fixture blessing', TRUE, 3, '2026-03-28T20:37:00Z', NOW()),
                (162, 'Fresh fixture blessing', TRUE, 0, NULL, NOW());
         INSERT INTO noctis_global_blessing_recipients(user_id, times_blessed, last_blessed_at)
         VALUES ('91', 1, '2026-03-26T20:37:00Z'), ('92', 5, '2026-03-25T20:37:00Z');",
    ).execute(&db).await.unwrap();
    let config: Schedule = sqlx::query_as("SELECT guild_id, channel_id, local_time, timezone FROM daily_blessing_config WHERE guild_id = '5621'")
        .fetch_one(&db).await.unwrap();
    let due_at = "2026-03-29T19:37:00Z".parse().unwrap();
    let now = "2026-03-29T19:37:05Z".parse().unwrap();
    let (day, _, next_run_at) = calendar(&config, now).unwrap();
    let occurrence = Occurrence {
        bot_id: UserId::new(91),
        due_at,
        day,
        now,
        next_run_at,
    };
    let members = ["91".to_owned(), "92".to_owned()];
    let active = ["91".to_owned(), "92".to_owned(), "93".to_owned()];
    let other = super::super::tests::fixture().await;
    let requests = std::sync::Mutex::new(Vec::new());
    let sends = async |message: CreateMessage, key| {
        requests
            .lock()
            .unwrap()
            .push((serde_json::to_value(message).unwrap(), key));
        None
    };
    let (one, two) = tokio::join!(
        dispatch(&db, &config, &occurrence, &members, &active, sends),
        dispatch(&other, &config, &occurrence, &members, &active, sends)
    );
    assert_eq!(one.unwrap(), BlessingOutcome::NeedsReconciliation);
    assert_eq!(two.unwrap(), BlessingOutcome::NeedsReconciliation);
    let key = {
        let sent = requests.lock().unwrap();
        assert_eq!(sent.len(), 1);
        let (created, key) = &sent[0];
        assert_eq!(created["content"], "<@91>\nFresh fixture blessing");
        assert_eq!(
            created["allowed_mentions"]["users"],
            serde_json::json!(["91"])
        );
        assert!(
            created["allowed_mentions"]["parse"]
                .as_array()
                .is_none_or(Vec::is_empty)
        );
        *key
    };
    db.close().await;
    assert_eq!(
        prior_outcome(&other, &config.guild_id, due_at)
            .await
            .unwrap(),
        Some(BlessingOutcome::NeedsReconciliation)
    );
    assert_eq!(
        dispatch(&other, &config, &occurrence, &members, &active, sends)
            .await
            .unwrap(),
        BlessingOutcome::NeedsReconciliation
    );
    assert_eq!(requests.lock().unwrap().len(), 1);
    assert!(!finalize(&other, Uuid::new_v4(), now).await.unwrap());
    let runs = tokio::join!(finalize(&other, key, now), finalize(&other, key, now));
    assert_ne!(runs.0.unwrap(), runs.1.unwrap());
    assert_eq!(
        prior_outcome(&other, &config.guild_id, due_at)
            .await
            .unwrap(),
        Some(BlessingOutcome::Complete { next_run_at })
    );
    let totals: (i64, i64, String) = sqlx::query_as(
        "SELECT m.times_sent, r.times_blessed, c.settings->>'last_post_on'
         FROM noctis_global_blessing_messages m, noctis_global_blessing_recipients r, daily_blessing_config c
         WHERE m.legacy_id = 162 AND r.user_id = '91' AND c.guild_id = '5621'",
    ).fetch_one(&other).await.unwrap();
    assert_eq!(totals, (1, 2, "2026-03-29".into()));
}
