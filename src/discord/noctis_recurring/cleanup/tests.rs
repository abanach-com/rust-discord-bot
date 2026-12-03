use std::{collections::BTreeSet, sync::Mutex};

use super::*;

struct RoomApi(Mutex<BTreeSet<String>>);

#[async_trait]
impl Rooms for RoomApi {
    async fn remove(&self, guild: &str, channel: &str, kind: ChannelType) -> Result<bool> {
        assert_eq!(guild, "5611");
        assert_eq!(
            kind,
            if channel == "54" {
                ChannelType::Text
            } else {
                ChannelType::Voice
            }
        );
        let mut removed = self.0.lock().unwrap();
        if removed.insert(channel.to_owned()) && channel == "51" {
            anyhow::bail!("synthetic response lost after deletion");
        }
        Ok(true)
    }
}

#[tokio::test]
#[ignore = "requires isolated M05_RECURRING_DATABASE_URL"]
async fn cleanup_honors_scope_age_occupancy_batch_and_reconciles_a_lost_delete() {
    let db = super::super::tests::fixture().await;
    let now = "2026-03-28T20:20:00Z".parse().unwrap();
    sqlx::raw_sql(
        "INSERT INTO noctis_recurring_schedules
            (legacy_id, job_kind, initial_run_at, attempt_count, max_attempts, guild_id, interval_seconds, age_seconds, batch_size)
         VALUES (153, 'tempvoice_cleanup', '2026-03-28T20:20:00Z', 0, 3, '5611', 17, 100, 1);
         INSERT INTO temp_voice_creators(guild_id, channel_id) VALUES ('5611','40'), ('5612','40');
         INSERT INTO temp_voice_channels(guild_id, channel_id, creator_channel_id, owner_user_id, name, last_empty_at)
         VALUES ('5611','51','40','81','Trial 1','2026-03-28T20:00:00Z'),
                ('5611','52','40','82','Occupied','2026-03-28T20:01:00Z'),
                ('5611','53','40','83','Recent','2026-03-28T20:19:00Z'),
                ('5611','55','40','85','Batch limit','2026-03-28T20:02:00Z'),
                ('5612','56','40','84','Other guild','2026-03-28T20:00:00Z');
         INSERT INTO temp_voice_text_chats(guild_id, voice_channel_id, text_channel_id) VALUES ('5611','51','54');",
    ).execute(&db).await.unwrap();
    let occupied = vec![
        ("5611".to_owned(), vec!["52".into()]),
        ("5612".to_owned(), vec![]),
    ];
    let discord = RoomApi(Mutex::new(BTreeSet::new()));
    let mut first = db.begin().await.unwrap();
    assert!(cleanup(&mut first, now, &occupied, &discord).await.is_err());
    first.rollback().await.unwrap();
    db.close().await;

    let restarted = super::super::tests::fixture().await;
    let mut retry = restarted.begin().await.unwrap();
    assert_eq!(
        cleanup(&mut retry, now, &occupied, &discord).await.unwrap(),
        60
    );
    retry.commit().await.unwrap();
    assert_eq!(
        *discord.0.lock().unwrap(),
        BTreeSet::from(["51".into(), "54".into()])
    );
    let rooms: Vec<(String, Option<Timestamp>)> = sqlx::query_as(
        "SELECT channel_id, last_empty_at FROM temp_voice_channels
         WHERE guild_id IN ('5611', '5612') ORDER BY channel_id",
    )
    .fetch_all(&restarted)
    .await
    .unwrap();
    assert_eq!(
        rooms.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(),
        ["52", "53", "55", "56"]
    );
    assert_eq!(rooms[0].1, None);
}
