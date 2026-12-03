use std::time::Duration;

use anyhow::{Result, ensure};
use serde::Serialize;
use sqlx::{PgPool, Postgres, Transaction};

use crate::{AppState, datetime::Timestamp, storage::Storage};

use super::{
    CatalogStatus, EconomyCategory, EconomyData, PoeGame, PriceSnapshot, WatchDirection,
    global_poe_economy, pob::GuildMember,
};

const WATCH_LIMIT: i64 = 25;

fn market_key(value: &str, len: usize) -> Result<String> {
    let value = value.trim();
    ensure!(
        !value.is_empty() && value.len() <= len && !value.chars().any(char::is_control),
        "Invalid league or item"
    );
    Ok(value.to_ascii_lowercase())
}

pub(crate) fn league_key(game: PoeGame, value: &str) -> Result<String> {
    let key = market_key(value, 120)?;
    match (game, key.as_str()) {
        (PoeGame::Poe2, "standard 2") => Ok("standard".to_owned()),
        (PoeGame::Poe2, "hardcore 2") => Ok("hardcore".to_owned()),
        _ => Ok(key),
    }
}

pub(crate) fn item_key(value: &str) -> Result<String> {
    let key = market_key(value, 120)?;
    Ok(super::currency_alias(&key).to_owned())
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Watch {
    pub league: String,
    pub item_key: String,
    pub threshold: Option<f64>,
    pub direction: Option<String>,
    pub enabled: bool,
    pub matched: bool,
    pub triggered_at: Option<Timestamp>,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Point {
    pub captured_at: Timestamp,
    pub price: f64,
}

pub(crate) async fn history(
    pool: &PgPool,
    game: PoeGame,
    league: &str,
    item: &str,
) -> Result<Vec<Point>> {
    Ok(sqlx::query_as(
        "SELECT captured_at, price FROM poe_price_history
         WHERE game = $1 AND league = $2 AND item_key = $3
         ORDER BY captured_at DESC LIMIT 168",
    )
    .bind(game.database_id())
    .bind(league)
    .bind(item)
    .fetch_all(pool)
    .await?)
}

pub(crate) async fn watches(
    pool: &PgPool,
    member: GuildMember<'_>,
    game: PoeGame,
) -> Result<Vec<Watch>> {
    let (guild, user) = member.ids();
    Ok(sqlx::query_as(
        "SELECT league, item_key, threshold, direction, enabled, matched, triggered_at
         FROM poe_price_watchlist WHERE guild_id = $1 AND user_id = $2 AND game = $3
         ORDER BY league, item_key LIMIT 100",
    )
    .bind(guild)
    .bind(user)
    .bind(game.database_id())
    .fetch_all(pool)
    .await?)
}

pub(crate) struct WatchInput<'a> {
    pub league: &'a str,
    pub item: &'a str,
    pub direction: WatchDirection,
    pub threshold: f64,
}

pub(crate) async fn save_watch(
    pool: &PgPool,
    member: GuildMember<'_>,
    game: PoeGame,
    input: WatchInput<'_>,
) -> Result<Option<Watch>> {
    ensure!(
        input.threshold.is_finite() && input.threshold > 0.0,
        "Invalid threshold"
    );
    let (guild, user) = member.ids();
    let mut tx = pool.begin().await?;
    lock_watches(&mut tx, member, game).await?;
    let record = sqlx::query_as(
        "INSERT INTO poe_price_watchlist (guild_id, user_id, game, league, item_key, direction, threshold, enabled)
         SELECT $1, $2, $3, $4, $5, $6, $7, TRUE
         WHERE (SELECT COUNT(*) FROM poe_price_watchlist
                WHERE guild_id = $1 AND user_id = $2 AND game = $3) < $8
            OR EXISTS (SELECT 1 FROM poe_price_watchlist
                       WHERE guild_id = $1 AND user_id = $2 AND game = $3 AND league = $4 AND item_key = $5)
         ON CONFLICT (guild_id, user_id, game, league, item_key) DO UPDATE
         SET direction = EXCLUDED.direction, threshold = EXCLUDED.threshold, enabled = TRUE,
             matched = FALSE, last_checked_at = statement_timestamp(), triggered_at = NULL
         WHERE (poe_price_watchlist.direction, poe_price_watchlist.threshold, poe_price_watchlist.enabled)
                IS DISTINCT FROM (EXCLUDED.direction, EXCLUDED.threshold, TRUE)
         RETURNING league, item_key, threshold, direction, enabled, matched, triggered_at",
    )
    .bind(guild).bind(user).bind(game.database_id()).bind(input.league).bind(input.item)
    .bind(match input.direction { WatchDirection::Above => "above", WatchDirection::Below => "below" })
    .bind(input.threshold).bind(WATCH_LIMIT).fetch_optional(&mut *tx).await?;
    let record = match record {
        Some(record) => Some(record),
        None => {
            sqlx::query_as(
                "SELECT league, item_key, threshold, direction, enabled, matched, triggered_at
             FROM poe_price_watchlist
             WHERE guild_id = $1 AND user_id = $2 AND game = $3 AND league = $4 AND item_key = $5",
            )
            .bind(guild)
            .bind(user)
            .bind(game.database_id())
            .bind(input.league)
            .bind(input.item)
            .fetch_optional(&mut *tx)
            .await?
        }
    };
    tx.commit().await?;
    Ok(record)
}

pub(crate) async fn remove_watch(
    pool: &PgPool,
    member: GuildMember<'_>,
    game: PoeGame,
    league: &str,
    item: &str,
) -> Result<bool> {
    let (guild, user) = member.ids();
    let mut tx = pool.begin().await?;
    lock_watches(&mut tx, member, game).await?;
    let deleted = sqlx::query(
        "DELETE FROM poe_price_watchlist
         WHERE guild_id = $1 AND user_id = $2 AND game = $3 AND league = $4 AND item_key = $5",
    )
    .bind(guild)
    .bind(user)
    .bind(game.database_id())
    .bind(league)
    .bind(item)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        != 0;
    tx.commit().await?;
    Ok(deleted)
}

async fn lock_watches(
    tx: &mut Transaction<'_, Postgres>,
    member: GuildMember<'_>,
    game: PoeGame,
) -> Result<()> {
    let (guild, user) = member.ids();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("poe:watches:{guild}:{user}:{}", game.namespace()))
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub async fn run_worker(state: AppState, mut shutdown: tokio::sync::broadcast::Receiver<()>) {
    let Storage::Postgres(store) = &state.storage else {
        return;
    };
    if state.config.is_offline_mode() {
        return;
    }
    let mut ticks = tokio::time::interval(Duration::from_secs(15 * 60));
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            _ = shutdown.recv() => return,
            _ = ticks.tick() => {}
        }
        tokio::select! {
            _ = shutdown.recv() => return,
            result = poll(store.pool()) => {
                if result.is_err() {
                    tracing::warn!("Failed to refresh Path of Exile price history");
                }
            }
        }
    }
}

async fn poll(pool: &PgPool) -> Result<()> {
    let economy = global_poe_economy()?;
    for game in [PoeGame::Poe1, PoeGame::Poe2] {
        let Ok(leagues) = economy.leagues(game).await else {
            continue;
        };
        let names: Vec<_> = leagues
            .value
            .iter()
            .map(|league| league.name.to_ascii_lowercase())
            .collect();
        let markets: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT league FROM poe_price_watchlist WHERE game = $1 AND enabled AND league = ANY($2)",
        ).bind(game.database_id()).bind(&names).fetch_all(pool).await?;
        for (index, league) in leagues.value.iter().enumerate() {
            if index != 0
                && !markets
                    .iter()
                    .any(|key| league.name.eq_ignore_ascii_case(key))
            {
                continue;
            }
            if let Ok(data) = economy
                .prices(game, Some(&league.id), EconomyCategory::Currency)
                .await
            {
                record(pool, &data).await?;
            }
        }
    }
    sqlx::query(
        "DELETE FROM poe_price_history WHERE ctid IN
         (SELECT ctid FROM poe_price_history
          WHERE captured_at < NOW() - INTERVAL '30 days' ORDER BY captured_at LIMIT 50000)",
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub(crate) async fn record(pool: &PgPool, data: &EconomyData<PriceSnapshot>) -> Result<()> {
    if data.status != CatalogStatus::Fresh || data.value.category != EconomyCategory::Currency {
        return Ok(());
    }
    let snapshot = &data.value;
    let game = snapshot.game.database_id();
    let league = league_key(snapshot.game, &snapshot.league)?;
    let (keys, prices): (Vec<_>, Vec<_>) = snapshot
        .prices
        .iter()
        .map(|(key, quote)| (key.as_str(), quote.chaos))
        .unzip();
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO poe_price_history (game, league, item_key, captured_at, price)
         SELECT $1, $2, q.item_key, $3, q.price
         FROM unnest($4::text[], $5::float8[]) AS q(item_key, price)
         ON CONFLICT DO NOTHING",
    )
    .bind(game)
    .bind(&league)
    .bind(data.confirmed_at)
    .bind(&keys)
    .bind(&prices)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE poe_price_watchlist AS w SET
             triggered_at = CASE WHEN NOT matched AND
               CASE direction WHEN 'above' THEN q.price >= threshold ELSE q.price <= threshold END
               THEN $3 ELSE triggered_at END,
             matched = CASE direction WHEN 'above' THEN q.price >= threshold ELSE q.price <= threshold END,
             last_checked_at = $3
         FROM unnest($4::text[], $5::float8[]) AS q(item_key, price)
         WHERE w.game = $1 AND w.league = $2 AND w.item_key = q.item_key AND w.enabled
           AND w.created_at <= $3 AND (w.last_checked_at IS NULL OR w.last_checked_at < $3)",
    ).bind(game).bind(&league).bind(data.confirmed_at).bind(&keys).bind(&prices)
    .execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, sync::Arc};

    use jiff::SignedDuration;
    use sqlx::migrate::MigrateDatabase;

    use super::*;
    use crate::integrations::providers::gaming_hub::CurrencyQuote;

    #[tokio::test]
    async fn price_watches_record_transitions_only_from_new_fresh_samples() {
        let Ok(url) = std::env::var("DATABASE_URL") else {
            eprintln!("Skipping PoE persistence test because DATABASE_URL is unset");
            return;
        };
        let mut url = url::Url::parse(&url).unwrap();
        assert!(matches!(
            url.host_str(),
            Some("127.0.0.1" | "localhost" | "[::1]")
        ));
        url.set_path(&format!("/poe_market_{}", uuid::Uuid::new_v4().simple()));
        Postgres::create_database(url.as_str()).await.unwrap();
        let pool = PgPool::connect(url.as_str()).await.unwrap();
        let fixture = pool.clone();
        let result = tokio::spawn(async move {
            for sql in [
                include_str!("../../../migrations/0074_noctis_poe_pob.sql"),
                include_str!("../../../migrations/0084_poe_watch_evaluation.sql"),
            ] {
                sqlx::raw_sql(sql).execute(&fixture).await.unwrap();
            }
            exercise_recording(&fixture).await;
        })
        .await;
        pool.close().await;
        Postgres::drop_database(url.as_str()).await.unwrap();
        result.unwrap();
    }

    async fn exercise_recording(pool: &PgPool) {
        let owner = GuildMember::new("101", "201").unwrap();
        let game = PoeGame::Poe2;
        for side in [WatchDirection::Above, WatchDirection::Below] {
            let member = if side == WatchDirection::Above {
                owner
            } else {
                GuildMember::new("101", "202").unwrap()
            };
            save_watch(
                pool,
                member,
                game,
                WatchInput {
                    league: "standard",
                    item: "divine orb",
                    direction: side,
                    threshold: 100.0,
                },
            )
            .await
            .unwrap()
            .unwrap();
        }
        let first = Timestamp::now() + SignedDuration::from_secs(60);
        let sample = |price, time, status| EconomyData {
            status,
            observed_at: time,
            confirmed_at: time,
            value: Arc::new(PriceSnapshot {
                game,
                league: "Standard".into(),
                category: EconomyCategory::Currency,
                exchange: None,
                prices: BTreeMap::from([(
                    "divine orb".into(),
                    CurrencyQuote {
                        name: "Divine Orb".into(),
                        chaos: price,
                        change: None,
                    },
                )]),
            }),
        };
        let at_minute = |offset| first + SignedDuration::from_mins(offset);
        for (price, minute, status) in [
            (100.0, 0, CatalogStatus::Fresh),
            (101.0, 1, CatalogStatus::Fresh),
            (90.0, 2, CatalogStatus::Stale),
            (90.0, 3, CatalogStatus::Fresh),
            (110.0, 4, CatalogStatus::Fresh),
            (90.0, 3, CatalogStatus::Fresh),
            (110.0, 4, CatalogStatus::Fresh),
        ] {
            record(pool, &sample(price, at_minute(minute), status))
                .await
                .unwrap();
        }
        let above = watches(pool, owner, game).await.unwrap().pop().unwrap();
        assert!(above.matched);
        assert!(above.triggered_at.unwrap().as_second() == at_minute(4).as_second());
        let below = watches(pool, GuildMember::new("101", "202").unwrap(), game)
            .await
            .unwrap()
            .pop()
            .unwrap();
        assert!(!below.matched);
        assert!(below.triggered_at.unwrap().as_second() == at_minute(3).as_second());
        assert_eq!(
            history(pool, game, "standard", "divine orb")
                .await
                .unwrap()
                .len(),
            4
        );
        assert!(
            history(pool, PoeGame::Poe1, "standard", "divine orb")
                .await
                .unwrap()
                .is_empty()
        );
    }
}
