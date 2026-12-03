use anyhow::{Result, ensure};
use sqlx::{AssertSqlSafe, PgConnection};

use crate::Mode;

const STEAM_SOURCES: &str = "
    SELECT s.legacy_id, m.legacy_game_key AS game_key, s.last_success_at
    FROM public.noctis_network_sources s
    JOIN public.arpg_network_monitors m
      ON (m.guild_id, m.legacy_id) = (s.guild_id, s.monitor_id)
    JOIN public.arpg_games g ON g.game_key = m.legacy_game_key
    WHERE s.source_type = 'steam_news' AND g.steam_app_id > 0
      AND s.source = g.steam_app_id::text";
const SOURCES: &str = "
    SELECT MIN(legacy_id) AS legacy_id, game_key, MAX(last_success_at) AS polled_at
      FROM steam_sources GROUP BY game_key";
const CURSORS: &str = "
    SELECT s.guild_id, s.monitor_id, a.legacy_id AS source_id,
           s.initialized_at, GREATEST(s.initialized_at, s.last_success_at) AS watermark_at
    FROM public.noctis_network_sources s
    JOIN steam_sources x ON s.legacy_id = x.legacy_id
    JOIN public.arpg_network_sources a ON a.game_key = x.game_key AND a.source_key = 'steam_news'
    WHERE s.initialized_at IS NOT NULL AND NOT EXISTS (
        SELECT 1 FROM public.noctis_network_item_history i
        WHERE (i.guild_id, i.monitor_id, i.source_id) = (s.guild_id, s.monitor_id, s.legacy_id)
          AND i.external_id !~ '^[0-9]{1,20}$'
    )";
const SEEN: &str = "
    SELECT guild_id, monitor_id, item_key, discovered_at AS first_seen_at
      FROM public.noctis_network_item_history";

pub(super) async fn sync(target: &mut PgConnection, mode: Mode) -> Result<u64> {
    if mode == Mode::DryRun {
        return Ok(0);
    }
    let has_news: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM public.noctis_network_sources)")
            .fetch_one(&mut *target)
            .await
            .map_err(|_| anyhow::anyhow!("could not inspect the imported news sources"))?;
    if !has_news {
        return Ok(0);
    }

    let ready: bool = sqlx::query_scalar(
        "SELECT to_regclass('public.arpg_monitor_source_cursors') IS NOT NULL
            AND to_regclass('public.arpg_monitor_seen_items') IS NOT NULL",
    )
    .fetch_one(&mut *target)
    .await
    .map_err(|_| anyhow::anyhow!("could not check the M-05 monitor contract"))?;
    ensure!(
        ready,
        "apply the M-05 monitor contract (0090) before importing news"
    );

    let views = format!(
        "WITH steam_sources AS ({STEAM_SOURCES}), expected_sources AS ({SOURCES}),
              expected_cursors AS ({CURSORS}), expected_seen AS ({SEEN})"
    );
    let mut written = 0;
    for (name, table, columns, projection) in [
        (
            "expected_sources",
            "arpg_network_sources",
            "legacy_id, game_key, source_key, polled_at",
            "legacy_id, game_key, 'steam_news', polled_at",
        ),
        (
            "expected_cursors",
            "arpg_monitor_source_cursors",
            "guild_id, monitor_id, source_id, initialized_at, watermark_at",
            "guild_id, monitor_id, source_id, initialized_at, watermark_at",
        ),
        (
            "expected_seen",
            "arpg_monitor_seen_items",
            "guild_id, monitor_id, item_key, first_seen_at",
            "guild_id, monitor_id, item_key, first_seen_at",
        ),
    ] {
        if mode == Mode::Apply {
            let sql = format!(
                "{views} INSERT INTO public.{table} ({columns}) SELECT {projection} FROM {name}
                 ON CONFLICT DO NOTHING"
            );
            written += sqlx::query(AssertSqlSafe(sql))
                .execute(&mut *target)
                .await
                .map_err(|_| anyhow::anyhow!("could not seed {table}"))?
                .rows_affected();
        }
    }

    // Existing native state must agree with the historical projection. Do not
    // reset cursors or mark a mismatched runtime configuration as verified.
    let check = format!(
        "{views}
         SELECT NOT EXISTS (
             SELECT game_key FROM expected_sources
             EXCEPT SELECT game_key FROM public.arpg_network_sources WHERE source_key = 'steam_news'
         ) AND NOT EXISTS (
             SELECT * FROM expected_cursors
             EXCEPT SELECT guild_id, monitor_id, source_id, initialized_at, watermark_at
                     FROM public.arpg_monitor_source_cursors
         ) AND NOT EXISTS (
             SELECT * FROM expected_seen
             EXCEPT SELECT guild_id, monitor_id, item_key, first_seen_at
                     FROM public.arpg_monitor_seen_items
         )"
    );
    let valid: bool = sqlx::query_scalar(AssertSqlSafe(check))
        .fetch_one(target)
        .await
        .map_err(|_| anyhow::anyhow!("could not verify native monitor cursors and seen keys"))?;
    ensure!(
        valid,
        "native monitor seed differs from the imported projection"
    );
    Ok(written)
}
