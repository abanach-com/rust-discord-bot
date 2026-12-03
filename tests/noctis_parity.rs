use std::str::FromStr;

use rusty_discord_bot::storage::{Storage, run_safe_migrations};
use serde::Deserialize;
use sqlx::postgres::PgConnectOptions;
use uuid::Uuid;

#[derive(Deserialize)]
struct MessageXpFixture {
    user_id: String,
    award: i64,
    cooldown_seconds: u32,
    expected_xp: i64,
    expected_messages: i64,
}

fn message_xp_fixture() -> MessageXpFixture {
    serde_json::from_str(include_str!("fixtures/noctis/message_xp.json"))
        .expect("valid synthetic message XP fixture")
}

async fn assert_message_xp_cooldown(store: &Storage, guild_id: &str, fixture: &MessageXpFixture) {
    let first = store
        .award_message_xp(
            guild_id,
            &fixture.user_id,
            fixture.award,
            fixture.cooldown_seconds,
        )
        .await
        .unwrap();
    let second = store
        .award_message_xp(
            guild_id,
            &fixture.user_id,
            fixture.award,
            fixture.cooldown_seconds,
        )
        .await
        .unwrap();
    let profile = store
        .get_member_progress(guild_id, &fixture.user_id)
        .await
        .unwrap();

    assert_eq!(first.awarded, fixture.award);
    assert_eq!(second.awarded, 0);
    assert_eq!(profile.xp, fixture.expected_xp);
    assert_eq!(profile.messages, fixture.expected_messages);
}

#[tokio::test]
async fn current_message_xp_cooldown_memory() {
    assert_message_xp_cooldown(
        &Storage::memory(),
        &u64::MAX.to_string(),
        &message_xp_fixture(),
    )
    .await;
}

#[tokio::test]
#[ignore = "requires a disposable local PostgreSQL 18.6 database named noctis_parity"]
async fn current_message_xp_cooldown_postgres() {
    let url = std::env::var("NOCTIS_PARITY_DATABASE_URL")
        .expect("set NOCTIS_PARITY_DATABASE_URL for the disposable local database");
    let options =
        PgConnectOptions::from_str(&url).expect("valid local PostgreSQL connection options");
    assert!(
        options.get_host() == "127.0.0.1"
            && options.get_socket().is_none()
            && options.get_database() == Some("noctis_parity"),
        "use 127.0.0.1 and a disposable database named noctis_parity"
    );

    let pool = sqlx::PgPool::connect_with(options).await.unwrap();
    let version: i32 = sqlx::query_scalar("SELECT current_setting('server_version_num')::integer")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(version, 180_006, "use the pinned PostgreSQL version");
    run_safe_migrations(&pool).await.unwrap();
    let store = Storage::postgres(pool);
    let Storage::Postgres(postgres) = &store else {
        panic!("expected PostgreSQL storage");
    };
    let fixture = message_xp_fixture();
    let guild_id = (Uuid::new_v4().as_u64_pair().1 | (1 << 63)).to_string();
    assert_message_xp_cooldown(&store, &guild_id, &fixture).await;

    let persisted = sqlx::query_as::<_, (String, String, String, String)>(
        "SELECT guild_id, user_id, pg_typeof(guild_id)::text, pg_typeof(user_id)::text
         FROM member_progress WHERE guild_id = $1 AND user_id = $2",
    )
    .bind(&guild_id)
    .bind(&fixture.user_id)
    .fetch_one(postgres.pool())
    .await
    .unwrap();
    assert_eq!(
        persisted,
        (
            guild_id,
            fixture.user_id,
            "text".to_owned(),
            "text".to_owned()
        )
    );
}
