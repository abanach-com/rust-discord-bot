//! PoE2 recurring-job adapter. The supervisor owns activation and the transaction.

use std::{collections::BTreeMap, time::Duration};

use anyhow::{Context as _, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Transaction, types::Json};

use crate::datetime::Timestamp;

use super::{
    CatalogStatus, EconomyCategory, ExchangeLine, ExchangeOverview, MAX_PRICES, PoeEconomy,
    PoeGame, global_poe_economy, valid_counter_currency,
};

pub const ECONOMY_INTERVAL_SECONDS: i64 = 3600;
pub(crate) const MARKET: &str = "poe_ninja_currency";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceStatus {
    Ready,
    Blocked(&'static str),
    NotPoe2,
}

/// The operator status, activate and resume paths can use the same source gate.
#[must_use]
pub fn source_status(job_kind: &str) -> SourceStatus {
    match job_kind {
        "poe2_economy_sync" => SourceStatus::Ready,
        "poe2_stats_sync" => SourceStatus::Blocked(
            "GGG does not document the legacy trade statistics feed for third-party use",
        ),
        "poe2_meta_sync" => SourceStatus::Blocked(
            "poe.ninja does not authorize the legacy build-index feed; no approved equivalent is configured",
        ),
        "poe2_builds_sync" => SourceStatus::Blocked(
            "poe.ninja does not authorize character exports; an approved build feed and verified asset manifest are required",
        ),
        _ => SourceStatus::NotPoe2,
    }
}

pub struct PreparedEconomy {
    league_id: String,
    league_name: String,
    sampled_at: Timestamp,
    rate_chaos: f64,
    rate_exalted: f64,
    rows: Vec<Quote>,
    hash: String,
}

#[derive(Serialize)]
struct Quote {
    currency_id: String,
    name: String,
    divine: f64,
    volume: i64,
    change7d: Option<f64>,
    exalted_milli: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Publication {
    Published,
    Unchanged,
}

/// Reuse the production HTTPS, DNS, rate-limit and ETag handling. At most one
/// league catalogue and one overview request are needed for the default market.
pub async fn prepare_economy() -> Result<PreparedEconomy> {
    tokio::time::timeout(Duration::from_secs(18), prepare_from(global_poe_economy()?))
        .await
        .context("PoE2 economy preparation timed out")?
}

pub(crate) async fn prepare_from(economy: &PoeEconomy) -> Result<PreparedEconomy> {
    let catalog = economy.leagues(PoeGame::Poe2).await?;
    ensure!(
        catalog.status == CatalogStatus::Fresh,
        "PoE2 league catalog is stale"
    );
    let league = catalog
        .value
        .first()
        .context("PoE2 has no active economy league")?;
    let data = economy
        .prices(PoeGame::Poe2, Some(&league.id), EconomyCategory::Currency)
        .await?;
    ensure!(
        data.status == CatalogStatus::Fresh,
        "PoE2 exchange overview is stale"
    );
    ensure!(
        data.value.league == league.id,
        "PoE2 league changed during preparation"
    );
    let exchange = data
        .value
        .exchange
        .as_ref()
        .context("Missing PoE2 exchange overview")?;
    prepare_snapshot(&league.id, &league.name, data.confirmed_at, exchange)
}

fn prepare_snapshot(
    league_id: &str,
    league_name: &str,
    sampled_at: Timestamp,
    overview: &ExchangeOverview,
) -> Result<PreparedEconomy> {
    ensure!(
        valid_label(league_id, 120) && valid_label(league_name, 64),
        "Invalid PoE2 league"
    );
    ensure!(
        (1..=MAX_PRICES).contains(&overview.lines.len()) && overview.items.len() <= MAX_PRICES,
        "PoE2 currency snapshot is empty or too large"
    );
    let mut names = BTreeMap::new();
    for item in &overview.items {
        ensure!(
            valid_counter_currency(&item.id)
                && item.id.len() <= 64
                && valid_label(&item.name, 96)
                && names.insert(item.id.as_str(), &item.name).is_none(),
            "Invalid or duplicate PoE2 currency metadata"
        );
    }

    // Unit rates are reference currencies per unit of the provider's primary.
    let rate = |currency: &str| -> Result<f64> {
        let value = if overview.core.primary == currency {
            1.0
        } else {
            *overview
                .core
                .rates
                .get(currency)
                .context("PoE2 reference currency rate is missing")?
        };
        ensure!(
            value.is_finite() && value > 0.0,
            "Invalid PoE2 reference rate"
        );
        Ok(value)
    };
    let divine_rate = rate("divine")?;
    let rate_chaos = rate("chaos")? / divine_rate;
    let rate_exalted = rate("exalted")? / divine_rate;
    ensure!(
        rate_chaos.is_finite()
            && rate_chaos > 0.0
            && rate_exalted.is_finite()
            && rate_exalted > 0.0,
        "Invalid PoE2 converted reference rates"
    );

    let mut rows = BTreeMap::new();
    for line in &overview.lines {
        let line = ExchangeLine::deserialize(line)
            .map_err(|_| anyhow::anyhow!("Invalid PoE2 currency line"))?;
        let name = names
            .get(line.id.as_str())
            .context("PoE2 line is missing currency metadata")?;
        let divine = line.primary_value * divine_rate;
        ensure!(
            divine.is_finite() && divine > 0.0 && (divine * rate_chaos).is_finite(),
            "Invalid PoE2 price"
        );
        let volume = rounded(
            line.volume_primary_value
                .context("PoE2 line is missing volume")?
                * divine_rate,
        )?;
        let exalted_milli = rounded(divine * rate_exalted * 1000.0)?;
        // The import's change column has no counter-currency field. The live
        // price route still exposes non-Divine trends with their actual pair.
        let change7d = line.sparkline.and_then(|change| {
            (line.max_volume_currency.as_deref() == Some("divine"))
                .then(|| change.measured("divine"))
                .flatten()
                .map(|change| change.percent)
        });
        let previous = rows.insert(
            line.id.clone(),
            Quote {
                currency_id: line.id,
                name: (*name).clone(),
                divine,
                volume,
                change7d,
                exalted_milli,
            },
        );
        ensure!(previous.is_none(), "Duplicate PoE2 currency line");
    }
    let rows: Vec<_> = rows.into_values().collect();
    let hash = format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&(
            league_id,
            league_name,
            rate_chaos,
            rate_exalted,
            overview.core.primary.as_str(),
            overview.core.secondary.as_deref(),
            &rows,
        ))?)
    );

    Ok(PreparedEconomy {
        league_id: league_id.to_owned(),
        league_name: league_name.to_owned(),
        sampled_at,
        rate_chaos,
        rate_exalted,
        rows,
        hash,
    })
}

fn valid_label(value: &str, max_len: usize) -> bool {
    !value.is_empty()
        && value == value.trim()
        && value.len() <= max_len
        && !value.chars().any(char::is_control)
}

fn rounded(value: f64) -> Result<i64> {
    ensure!(value >= 0.0, "Negative PoE2 numeric value");
    let value = value.round();
    ensure!(
        (0.0..i64::MAX as f64).contains(&value),
        "PoE2 numeric value is out of range"
    );
    Ok(value as i64)
}

/// Replace one complete provider snapshot in the caller's claim transaction.
/// The supervisor commits this effect with the next deadline, or rolls both back.
pub async fn publish_economy(
    tx: &mut Transaction<'_, Postgres>,
    snapshot: &PreparedEconomy,
) -> Result<Publication> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('poe2:currency:publish', 0))")
        .execute(&mut **tx)
        .await?;

    let (already_seen, same_content, latest_market): (bool, bool, bool) = sqlx::query_as(
        "SELECT COALESCE(GREATEST(
            (SELECT MAX(updated_at) FROM public.noctis_poe2_economy_quotes WHERE league_name = $1),
            (SELECT updated_at FROM public.poe2_economy_meta WHERE league = $1 AND market = $2)
         ) >= $3::TIMESTAMPTZ, FALSE),
           COALESCE((SELECT metadata ->> 'digest' = $4
               FROM public.poe2_economy_meta WHERE league = $1 AND market = $2), FALSE),
           $3 > COALESCE((SELECT MAX(updated_at)
               FROM public.poe2_economy_meta WHERE market = $2), '-infinity'::TIMESTAMPTZ)",
    )
    .bind(&snapshot.league_name)
    .bind(MARKET)
    .bind(snapshot.sampled_at)
    .bind(&snapshot.hash)
    .fetch_one(&mut **tx)
    .await?;
    if already_seen {
        return Ok(Publication::Unchanged);
    }

    sqlx::query(
        "INSERT INTO public.poe2_economy_meta
            (league, market, updated_at, metadata, primary_currency, rate_chaos, rate_exalted)
         VALUES ($1, $2, $3, $4, 'divine', $5, $6)
         ON CONFLICT (league, market) DO UPDATE SET
            updated_at = EXCLUDED.updated_at, metadata = EXCLUDED.metadata,
            primary_currency = EXCLUDED.primary_currency,
            rate_chaos = EXCLUDED.rate_chaos, rate_exalted = EXCLUDED.rate_exalted",
    )
    .bind(&snapshot.league_name)
    .bind(MARKET)
    .bind(snapshot.sampled_at)
    .bind(json!({"provider_league_id": snapshot.league_id, "digest": snapshot.hash}))
    .bind(snapshot.rate_chaos)
    .bind(snapshot.rate_exalted)
    .execute(&mut **tx)
    .await?;

    if !same_content {
        sqlx::query("DELETE FROM public.noctis_poe2_economy_quotes WHERE league_name = $1")
            .bind(&snapshot.league_name)
            .execute(&mut **tx)
            .await?;
        sqlx::query(
            "INSERT INTO public.noctis_poe2_economy_quotes
            (league_name, currency_id, name, divine, volume, change7d, updated_at)
         SELECT $1, currency_id, name, divine, volume, change7d, $2
         FROM jsonb_to_recordset($3) AS
            q(currency_id TEXT, name TEXT, divine FLOAT8, volume BIGINT, change7d FLOAT8)",
        )
        .bind(&snapshot.league_name)
        .bind(snapshot.sampled_at)
        .bind(Json(&snapshot.rows))
        .execute(&mut **tx)
        .await?;
    }

    // Imported crafting prices are global estimates for the default league.
    // Match unambiguous exact names and touch only price fields, never mechanics.
    if latest_market {
        sqlx::query(
            "WITH candidates AS (
             SELECT c.legacy_id, q.divine, q.change7d, q.exalted_milli,
                    COUNT(*) OVER (PARTITION BY c.legacy_id) AS quotes,
                    COUNT(*) OVER (PARTITION BY q.name) AS currencies
               FROM public.poe2_currencies c JOIN jsonb_to_recordset($1)
                   AS q(name TEXT, divine FLOAT8, change7d FLOAT8, exalted_milli BIGINT)
                 ON c.name = q.name
         )
         UPDATE public.poe2_currencies c SET value_exalt = q.exalted_milli,
             value_divine = q.divine, change_7d = q.change7d, price_updated_at = $2
         FROM candidates q WHERE c.legacy_id = q.legacy_id AND q.quotes = 1 AND q.currencies = 1
              AND (c.price_updated_at IS NULL OR c.price_updated_at < $2)",
        )
        .bind(Json(&snapshot.rows))
        .bind(snapshot.sampled_at)
        .execute(&mut **tx)
        .await?;
    }

    Ok(if same_content {
        Publication::Unchanged
    } else {
        Publication::Published
    })
}

#[cfg(test)]
pub(crate) use tests::fixture_economy;

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Instant};

    use jiff::SignedDuration;
    use sqlx::{PgPool, migrate::MigrateDatabase};

    use super::*;
    use crate::integrations::providers::gaming_hub::{
        CachedEconomy, EconomyLeague, PriceSnapshot, parse_poe2,
    };

    const FIXTURE: &str = r#"{
        "core": {"primary":"chaos","secondary":"exalted","rates":{"divine":0.01,"exalted":2}},
        "items":[{"id":"fixture-orb","name":"Fixture Orb"},{"id":"divine","name":"Divine Orb"}],
        "lines":[
            {"id":"fixture-orb","primaryValue":40,"volumePrimaryValue":200,
             "maxVolumeCurrency":"exalted","sparkline":{"totalChange":20,"data":[1,2]}},
            {"id":"divine","primaryValue":100,"volumePrimaryValue":1000}
        ]
    }"#;

    #[test]
    fn only_the_documented_public_source_is_ready() {
        assert_eq!(source_status("poe2_economy_sync"), SourceStatus::Ready);
        for kind in ["poe2_stats_sync", "poe2_meta_sync", "poe2_builds_sync"] {
            assert!(
                matches!(source_status(kind), SourceStatus::Blocked(_)),
                "{kind}"
            );
        }
        assert_eq!(source_status("daily_blessing"), SourceStatus::NotPoe2);
    }

    pub(crate) async fn fixture_economy() -> PoeEconomy {
        let economy = PoeEconomy::new().unwrap();
        let now = Timestamp::now();
        let overview = serde_json::from_str(FIXTURE).unwrap();
        let prices = parse_poe2(&overview).unwrap();
        let mut state = economy.state(PoeGame::Poe2).lock().await;
        state.leagues.cached = Some(CachedEconomy {
            value: Arc::new(vec![EconomyLeague {
                id: "fixture".into(),
                name: "Fixture league".into(),
            }]),
            observed_at: now,
            confirmed_at: now,
            validated_at: Instant::now(),
            etag: None,
        });
        let slot = state
            .snapshots
            .entry(("fixture".into(), EconomyCategory::Currency))
            .or_default();
        slot.cached = Some(CachedEconomy {
            value: Arc::new(PriceSnapshot {
                game: PoeGame::Poe2,
                league: "fixture".into(),
                category: EconomyCategory::Currency,
                prices,
                exchange: Some(overview),
            }),
            observed_at: now,
            confirmed_at: now,
            validated_at: Instant::now(),
            etag: None,
        });
        drop(state);
        economy
    }

    #[tokio::test]
    async fn uses_shared_cache_and_refuses_a_stale_or_partial_observation() {
        let economy = fixture_economy().await;
        let now = Timestamp::now();
        let prepared = prepare_from(&economy).await.unwrap();
        assert_eq!((prepared.rate_chaos, prepared.rate_exalted), (100.0, 200.0));
        assert_eq!(prepared.rows[1].divine, 0.4);
        assert_eq!(prepared.rows[1].exalted_milli, 80_000);
        assert_eq!(prepared.rows[1].volume, 2);
        assert!(prepared.rows[1].change7d.is_none());

        let mut state = economy.state(PoeGame::Poe2).lock().await;
        let slot = state
            .snapshots
            .get_mut(&("fixture".into(), EconomyCategory::Currency))
            .unwrap();
        slot.cached.as_mut().unwrap().validated_at = Instant::now() - Duration::from_secs(3700);
        slot.retry_at = Some(Instant::now() + Duration::from_secs(60));
        drop(state);
        assert!(
            prepare_from(&economy)
                .await
                .err()
                .unwrap()
                .to_string()
                .contains("is stale")
        );

        let mut partial: ExchangeOverview = serde_json::from_str(FIXTURE).unwrap();
        partial
            .lines
            .push(json!({"id":"missing","primaryValue":8,"volumePrimaryValue":12}));
        assert!(prepare_snapshot("fixture", "Fixture league", now, &partial).is_err());
        assert!(rounded(-0.2).is_err());
    }

    #[tokio::test]
    async fn poe2_recurrence_publishes_atomically_and_keeps_imported_data_on_retry() {
        let Ok(url) = std::env::var("DATABASE_URL") else {
            eprintln!("Skipping the PoE2 recurring database test because DATABASE_URL is unset");
            return;
        };
        let mut url = url::Url::parse(&url).unwrap();
        assert!(matches!(
            url.host_str(),
            Some("127.0.0.1" | "localhost" | "[::1]")
        ));
        url.set_path(&format!("/poe2_sync_{}", uuid::Uuid::new_v4().simple()));
        Postgres::create_database(url.as_str()).await.unwrap();
        let pool = PgPool::connect(url.as_str()).await.unwrap();
        let fixture = pool.clone();
        let dsn = url.to_string();
        let result = tokio::spawn(async move {
            crate::storage::run_safe_migrations(&fixture).await.unwrap();
            exercise_publication(&fixture, &dsn).await;
        })
        .await;
        pool.close().await;
        Postgres::drop_database(url.as_str()).await.unwrap();
        result.unwrap();
    }

    async fn exercise_publication(pool: &PgPool, dsn: &str) {
        sqlx::query(
            "INSERT INTO noctis_poe2_economy_quotes
            (league_name,currency_id,name,divine,volume,updated_at)
            VALUES ('Fixture league','imported','Previous Orb',0.3,1,NOW() - INTERVAL '1 hour'),
                   ('Other league','preserved','Other Orb',0.3,1,NOW())",
        )
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO poe2_currencies (legacy_id,currency_key,name,value_exalt,mechanic_class)
            VALUES (1,'Fixture Orb','Fixture Orb',150,'test-mechanic'),
                   (2,'Untouched Orb','Untouched Orb',200,'other-mechanic')",
        )
        .execute(pool)
        .await
        .unwrap();
        let sample_time = Timestamp::now() + SignedDuration::from_secs(60);
        let snapshot = Arc::new(
            prepare_snapshot(
                "fixture",
                "Fixture league",
                sample_time,
                &serde_json::from_str(FIXTURE).unwrap(),
            )
            .unwrap(),
        );
        let next_worker = PgPool::connect(dsn).await.unwrap();
        let mut publication = pool.begin().await.unwrap();
        assert_eq!(
            publish_economy(&mut publication, &snapshot).await.unwrap(),
            Publication::Published
        );
        let reader = crate::storage::Storage::postgres(next_worker.clone());
        assert_eq!(
            reader
                .list_noctis_poe2_quotes("Fixture league")
                .await
                .unwrap()[0]
                .currency_id,
            "imported"
        );

        let contender = {
            let other = next_worker.clone();
            let snapshot = snapshot.clone();
            tokio::spawn(async move {
                let mut tx = other.begin().await.unwrap();
                let result = publish_economy(&mut tx, &snapshot).await.unwrap();
                tx.commit().await.unwrap();
                result
            })
        };
        publication.commit().await.unwrap();
        assert_eq!(contender.await.unwrap(), Publication::Unchanged);

        let visible = reader
            .list_noctis_poe2_quotes("Fixture league")
            .await
            .unwrap();
        assert_eq!(visible.len(), 2);
        assert_eq!(visible[0].currency_id, "divine");
        assert_eq!(
            reader
                .list_noctis_poe2_quotes("Other league")
                .await
                .unwrap()[0]
                .currency_id,
            "preserved"
        );
        assert_eq!(
            sqlx::query_as::<_, (i64, String)>(
                "SELECT value_exalt, mechanic_class FROM poe2_currencies WHERE legacy_id = 1"
            )
            .fetch_one(pool)
            .await
            .unwrap(),
            (80_000, "test-mechanic".into()),
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT value_exalt FROM poe2_currencies WHERE legacy_id = 2"
            )
            .fetch_one(pool)
            .await
            .unwrap(),
            200,
        );

        // Fail after the quotes have been replaced, in the crafting-price update.
        sqlx::query(
            "ALTER TABLE poe2_currencies ADD CONSTRAINT fixture_limit CHECK (value_exalt <= 80000)",
        )
        .execute(pool)
        .await
        .unwrap();
        let mut different: ExchangeOverview = serde_json::from_str(FIXTURE).unwrap();
        different.lines[0]["primaryValue"] = json!(50);
        let later = sample_time + SignedDuration::from_secs(3600);
        let later_snapshot =
            prepare_snapshot("fixture", "Fixture league", later, &different).unwrap();
        let mut failed = pool.begin().await.unwrap();
        assert!(publish_economy(&mut failed, &later_snapshot).await.is_err());
        failed.rollback().await.unwrap();
        assert_eq!(
            reader
                .list_noctis_poe2_quotes("Fixture league")
                .await
                .unwrap()[1]
                .divine,
            0.4
        );

        sqlx::query("ALTER TABLE poe2_currencies DROP CONSTRAINT fixture_limit")
            .execute(pool)
            .await
            .unwrap();
        next_worker.close().await;
        let restarted = PgPool::connect(dsn).await.unwrap();
        let mut tx = restarted.begin().await.unwrap();
        assert_eq!(
            publish_economy(&mut tx, &later_snapshot).await.unwrap(),
            Publication::Published
        );
        tx.commit().await.unwrap();
        let reader = crate::storage::Storage::postgres(restarted.clone());
        assert_eq!(
            reader
                .list_noctis_poe2_quotes("Fixture league")
                .await
                .unwrap()[1]
                .divine,
            0.5
        );

        let mut replay = restarted.begin().await.unwrap();
        assert_eq!(
            publish_economy(&mut replay, &snapshot).await.unwrap(),
            Publication::Unchanged
        );
        replay.commit().await.unwrap();
        assert_eq!(
            reader
                .list_noctis_poe2_quotes("Fixture league")
                .await
                .unwrap()[1]
                .divine,
            0.5
        );
        // A switch back to a previously published league must restore its
        // crafting estimates even though its exchange rows have not changed.
        let second_market = prepare_snapshot(
            "second",
            "Second fixture league",
            later + SignedDuration::from_secs(60),
            &serde_json::from_str(FIXTURE).unwrap(),
        )
        .unwrap();
        let mut switch = restarted.begin().await.unwrap();
        assert_eq!(
            publish_economy(&mut switch, &second_market).await.unwrap(),
            Publication::Published
        );
        switch.commit().await.unwrap();
        let returned_market = prepare_snapshot(
            "fixture",
            "Fixture league",
            later + SignedDuration::from_secs(120),
            &different,
        )
        .unwrap();
        let mut switch_back = restarted.begin().await.unwrap();
        assert_eq!(
            publish_economy(&mut switch_back, &returned_market)
                .await
                .unwrap(),
            Publication::Unchanged
        );
        switch_back.commit().await.unwrap();
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT value_exalt FROM poe2_currencies WHERE legacy_id = 1"
            )
            .fetch_one(&restarted)
            .await
            .unwrap(),
            100_000,
        );
        restarted.close().await;
    }
}
