use std::sync::Mutex;

use serde_json::{Value, json};

use super::*;

fn synthetic_feed(news: &[(&str, &str, i64)], clock: Timestamp) -> Vec<Post> {
    let news: Vec<_> = news
        .iter()
        .map(|(id, title, offset)| {
            json!({
                "gid": id, "title": title, "author": "Fixture editor",
                "url": format!("https://steamcommunity.com/news/{id}"),
                "date": clock.as_second() + offset,
            })
        })
        .collect();
    let body = serde_json::to_vec(&json!({"appnews":{"appid":55213,"newsitems":news}})).unwrap();
    super::super::news::decode_posts(&body, 55213, clock).unwrap()
}

#[test]
fn respects_ascii_term_boundaries_exclusions_and_valid_source_ids() {
    assert!(contains_term("new season patch", "season"));
    assert!(!contains_term("preseason", "season"));
    assert!(!contains_term("seasonal guide", "season"));
    assert!(contains_term("test-tag: patch", "test-tag"));
    assert_eq!(app_id("55213"), Some(55213));
    for raw in ["0", "055213", "55213?feed=x", "https://example.test/55213"] {
        assert_eq!(app_id(raw), None);
    }
}

#[tokio::test]
#[ignore = "requires two imported monitors in a disposable loopback PostgreSQL fixture"]
async fn m05_monitor_imported_monitors_keep_sources_filters_limits_channels_and_history_separate() {
    let db = super::super::monitor_fixture().await;
    let guilds = ["1101".into(), "1102".into()];
    assert!(active_monitors(&db, &guilds).await.unwrap().is_empty());
    assert_eq!(sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM noctis_network_item_history WHERE legacy_id > 0 AND guild_id IN ('1101','1102')",
    ).fetch_one(&db).await.unwrap(), 4);
    sqlx::query(
        "UPDATE arpg_network_monitors SET enabled = TRUE WHERE guild_id IN ('1101','1102')",
    )
    .execute(&db)
    .await
    .unwrap();
    let monitors = active_monitors(&db, &guilds).await.unwrap();
    assert_eq!(
        monitors
            .iter()
            .map(|m| (m.guild_id.as_str(), m.channel_id.as_str(), m.limit))
            .collect::<Vec<_>>(),
        [("1101", "2118", 2), ("1102", "2119", 3)]
    );
    let a = &monitors[0];
    let b = &monitors[1];
    let a_sources = sources(&db, a).await.unwrap();
    let b_sources = sources(&db, b).await.unwrap();
    assert_eq!(a_sources.iter().map(|s| s.id).collect::<Vec<_>>(), [71]);
    assert_eq!(b_sources.iter().map(|s| s.id).collect::<Vec<_>>(), [72]);
    let first = "2026-03-29T21:00:00Z".parse::<Timestamp>().unwrap();
    let old = synthetic_feed(
        &[
            ("533", "Season announced", -1),
            ("989", "Season unknown to importer", -2),
        ],
        first,
    );
    for (m, source) in [(a, &a_sources[0]), (b, &b_sources[0])] {
        ingest(&db, m, source, &old, first).await.unwrap();
        dispatch(&db, m, first, |_| async {
            panic!("an imported monitor must start silently");
        })
        .await
        .unwrap();
    }

    let later = first
        .checked_add(jiff::SignedDuration::from_secs(300))
        .unwrap();
    let posts = synthetic_feed(
        &[
            ("533", "Season old id, refreshed timestamp", -1),
            ("989", "Season baseline id, refreshed timestamp", -1),
            ("801", "Season guide", -5),
            ("802", "Season test-tag announcement", -4),
            ("803", "Preseason news", -3),
            ("804", "Season race", -2),
            ("805", "Season patch", -1),
            ("806", "Season future", 1),
        ],
        later,
    );
    ingest(&db, a, &a_sources[0], &posts, later).await.unwrap();
    ingest(&db, b, &b_sources[0], &posts, later).await.unwrap();
    // An identically named monitor in another guild cannot consume this source.
    ingest(&db, b, &a_sources[0], &posts, later).await.unwrap();

    let accepted = Mutex::new(Vec::<(String, Value)>::new());
    let transport = |guild_channel: &'static str| {
        let captured = &accepted;
        move |message| async move {
            captured
                .lock()
                .unwrap()
                .push((guild_channel.into(), serde_json::to_value(message).unwrap()));
            (guild_channel == "2119").then(|| "799".into())
        }
    };
    let other = super::super::monitor_fixture().await;
    let (a1, a2) = tokio::join!(
        dispatch(&db, a, later, transport("2118")),
        dispatch(&other, a, later, transport("2118")),
    );
    a1.unwrap();
    a2.unwrap();
    dispatch(&db, b, later, transport("2119")).await.unwrap();
    db.close().await;
    dispatch(&other, a, later, transport("2118")).await.unwrap();
    dispatch(&other, b, later, transport("2119")).await.unwrap();

    {
        let delivered = accepted.lock().unwrap();
        let titles = |channel: &str| {
            let mut titles = delivered
                .iter()
                .filter(|(id, _)| id == channel)
                .map(|(_, item)| item["embeds"][0]["title"].as_str().unwrap())
                .collect::<Vec<_>>();
            titles.sort_unstable();
            titles
        };
        assert_eq!(titles("2118"), ["Season guide", "Season race"]);
        assert_eq!(
            titles("2119"),
            [
                "Preseason news",
                "Season guide",
                "Season test-tag announcement"
            ]
        );
    }
    let status: Vec<(String, String, i64)> = sqlx::query_as(
        "SELECT guild_id, state, count(*) FROM noctis_network_item_history
         WHERE legacy_id < 0 AND state IN ('posted','delivering') GROUP BY guild_id,state ORDER BY guild_id",
    ).fetch_all(&other).await.unwrap();
    assert_eq!(
        status,
        [
            ("1101".into(), "delivering".into(), 2),
            ("1102".into(), "posted".into(), 3)
        ]
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>(
            "SELECT state FROM noctis_network_item_history WHERE legacy_id = 84"
        )
        .fetch_one(&other)
        .await
        .unwrap(),
        "pending"
    );

    // Wait out the posting limit. A limiter alone cannot hide a replay here.
    let after_restart = later + jiff::SignedDuration::from_secs(301);
    let previously_sent = accepted.lock().unwrap().len();
    for (m, source, channel) in [(a, &a_sources[0], "2118"), (b, &b_sources[0], "2119")] {
        ingest(&other, m, source, &posts, after_restart)
            .await
            .unwrap();
        dispatch(&other, m, after_restart, transport(channel))
            .await
            .unwrap();
    }
    let delivered = accepted.lock().unwrap();
    let remaining: Vec<_> = delivered[previously_sent..]
        .iter()
        .map(|(channel, body)| {
            (
                channel.as_str(),
                body["embeds"][0]["title"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        remaining,
        [
            ("2118", "Season patch"),
            ("2119", "Season race"),
            ("2119", "Season patch")
        ],
    );
}
