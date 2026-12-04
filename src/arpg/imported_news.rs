use std::{collections::HashMap, future::Future};

use anyhow::{Result, ensure};
use jiff::Timestamp;
use serenity::all::{
    ChannelType, Context, CreateAllowedMentions, CreateEmbed, CreateEmbedFooter, CreateMessage,
    Nonce, Permissions,
};
use sqlx::{PgPool, Postgres, Transaction};

use crate::discord::noctis_community::discord_channel;

use super::{
    network_item_key,
    news::{Post, fetch_posts},
    should_publish_news,
};

#[derive(sqlx::FromRow)]
struct Monitor {
    guild_id: String,
    id: i64,
    channel_id: String,
    include_terms: Vec<String>,
    exclude_terms: Vec<String>,
    limit: i16,
}

#[derive(sqlx::FromRow)]
struct Source {
    id: i64,
    source: String,
    strict: bool,
}

#[derive(sqlx::FromRow)]
struct Delivery {
    id: i64,
    source_label: String,
    title: String,
    url: String,
}

const MODULE: &str = "noctis_imported_arpg";
const MINUTE: i64 = 60;

async fn active_monitors(pool: &PgPool, guilds: &[String]) -> Result<Vec<Monitor>> {
    Ok(sqlx::query_as(
        "SELECT guild_id, legacy_id AS id, channel_id,
                COALESCE(include_terms, ARRAY[]::TEXT[]) AS include_terms,
                COALESCE(exclude_terms, ARRAY[]::TEXT[]) AS exclude_terms,
                LEAST(8, GREATEST(1, COALESCE(max_posts_per_poll, 1)))::SMALLINT AS limit
         FROM arpg_network_monitors m
         WHERE guild_id = ANY($1) AND enabled AND legacy_enabled IS NOT NULL
           AND EXISTS (
               SELECT 1 FROM noctis_network_sources s
               WHERE (s.guild_id, s.monitor_id) = (m.guild_id, m.legacy_id)
                 AND s.enabled AND s.source_type = 'steam_news'
           )
         ORDER BY guild_id, legacy_id",
    )
    .bind(guilds)
    .fetch_all(pool)
    .await?)
}

async fn sources(pool: &PgPool, monitor: &Monitor) -> Result<Vec<Source>> {
    Ok(sqlx::query_as(
        "SELECT legacy_id AS id, source, relevance_mode = 'strict' AS strict
         FROM noctis_network_sources
         WHERE guild_id = $1 AND monitor_id = $2 AND enabled AND source_type = 'steam_news'
           AND (next_attempt_at IS NULL OR next_attempt_at <= NOW())
         ORDER BY legacy_id",
    )
    .bind(&monitor.guild_id)
    .bind(monitor.id)
    .fetch_all(pool)
    .await?)
}

pub(super) async fn tick(
    ctx: &Context,
    pool: &PgPool,
    client: &reqwest::Client,
    guilds: &[String],
) -> Result<()> {
    // Identical public requests can share one response. Filters, watermarks,
    // authorization and delivery claims still belong to each monitor.
    let mut fetched = HashMap::new();
    for monitor in active_monitors(pool, guilds).await? {
        let result = async {
            let channel = discord_channel(ctx, &monitor.guild_id, &monitor.channel_id).await?;
            ensure!(
                matches!(channel.kind, ChannelType::Text | ChannelType::News),
                "news monitor requires a text or announcement channel"
            );
            super::monitor_permissions(
                ctx,
                &channel,
                Permissions::VIEW_CHANNEL | Permissions::SEND_MESSAGES | Permissions::EMBED_LINKS,
            )
            .await?;
            for source in sources(pool, &monitor).await? {
                let Some(app_id) = app_id(&source.source) else {
                    tracing::warn!(source_id = source.id, "invalid imported Steam AppID");
                    continue;
                };
                let (now, posts) = match fetched.entry(app_id) {
                    std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        let now = Timestamp::now();
                        let posts = fetch_posts(client, app_id, now).await;
                        entry.insert((now, posts))
                    }
                };
                match posts {
                    Ok(posts) => ingest(pool, &monitor, &source, posts, *now).await?,
                    Err(_) => {
                        tracing::warn!(source_id = source.id, "imported Steam source unavailable")
                    }
                }
            }
            dispatch(
                pool,
                &monitor,
                Timestamp::now(),
                move |message| async move {
                    let receipt = tokio::time::timeout(
                        std::time::Duration::from_secs(8),
                        channel.id.send_message(&ctx.http, message),
                    )
                    .await
                    .ok()?
                    .ok()?;
                    (receipt.channel_id == channel.id
                        && receipt.author.id == ctx.cache.current_user().id
                        && receipt.webhook_id.is_none())
                    .then(|| receipt.id.to_string())
                },
            )
            .await
        }
        .await;
        if let Err(error) = result {
            tracing::warn!(monitor_id = monitor.id, %error, "imported news monitor failed");
        }
    }
    Ok(())
}

fn app_id(raw: &str) -> Option<u32> {
    let n: u32 = raw.parse().ok()?;
    (n != 0 && n.to_string() == raw).then_some(n)
}

fn contains_term(text: &str, term: &str) -> bool {
    if term.is_empty() {
        return false;
    }
    let bytes = text.as_bytes();
    text.match_indices(term).any(|(start, _)| {
        let end = start + term.len();
        let starts = (!term.as_bytes()[0].is_ascii_alphanumeric())
            || start == 0
            || !bytes[start - 1].is_ascii_alphanumeric();
        let ends = (!term.as_bytes()[term.len() - 1].is_ascii_alphanumeric())
            || end == bytes.len()
            || !bytes[end].is_ascii_alphanumeric();
        starts && ends
    })
}

fn relevant(monitor: &Monitor, strict: bool, post: &Post) -> bool {
    let haystack = format!("{} {}", post.item.title, post.item.author).to_ascii_lowercase();
    let matches = |term: &String| contains_term(&haystack, &term.to_ascii_lowercase());
    !monitor.exclude_terms.iter().any(matches)
        && (!strict || monitor.include_terms.iter().any(matches))
}

async fn lock_monitor(tx: &mut Transaction<'_, Postgres>, monitor: &Monitor) -> Result<bool> {
    Ok(sqlx::query_scalar::<_, bool>(
        "SELECT TRUE FROM arpg_network_monitors
         WHERE guild_id = $1 AND legacy_id = $2 AND enabled AND channel_id = $3
           AND legacy_enabled IS NOT NULL
           AND COALESCE(include_terms, ARRAY[]::TEXT[]) = $4
           AND COALESCE(exclude_terms, ARRAY[]::TEXT[]) = $5
           AND LEAST(8, GREATEST(1, COALESCE(max_posts_per_poll, 1))) = $6
         FOR UPDATE",
    )
    .bind(&monitor.guild_id)
    .bind(monitor.id)
    .bind(&monitor.channel_id)
    .bind(&monitor.include_terms)
    .bind(&monitor.exclude_terms)
    .bind(monitor.limit)
    .fetch_optional(&mut **tx)
    .await?
    .is_some())
}

async fn ingest(
    pool: &PgPool,
    monitor: &Monitor,
    source: &Source,
    posts: &[Post],
    now: Timestamp,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    if !lock_monitor(&mut tx, monitor).await? {
        return Ok(());
    }
    let enabled: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM noctis_network_sources
          WHERE guild_id = $1 AND monitor_id = $2 AND legacy_id = $3 AND enabled
             AND source_type = 'steam_news' AND source = $4 AND (relevance_mode = 'strict') = $5)",
    )
    .bind(&monitor.guild_id)
    .bind(monitor.id)
    .bind(source.id)
    .bind(&source.source)
    .bind(source.strict)
    .fetch_one(&mut *tx)
    .await?;
    if !enabled {
        return Ok(());
    }
    let key = format!("monitor:{}:source:{}", monitor.id, source.id);
    let cursor: Option<(jiff_sqlx::Timestamp, jiff_sqlx::Timestamp)> = sqlx::query_as(
        "SELECT (value->>'watermark')::TIMESTAMPTZ, (value->>'observed_at')::TIMESTAMPTZ
         FROM module_kv WHERE guild_id = $1 AND module_id = $2 AND key = $3",
    )
    .bind(&monitor.guild_id)
    .bind(MODULE)
    .bind(&key)
    .fetch_optional(&mut *tx)
    .await?;
    if cursor.is_some_and(|(_, observed)| observed.to_jiff() >= now) {
        return Ok(());
    }
    let baseline = cursor.map(|(watermark, _)| watermark.to_jiff());

    for post in posts
        .iter()
        .filter(|post| relevant(monitor, source.strict, post))
    {
        let published: i64 = post.published_at.as_second();
        let state = if should_publish_news(baseline, post.published_at, now) {
            "pending"
        } else {
            "suppressed"
        };
        let item_key = network_item_key("steam_news", &post.item.gid, &post.item.url);
        sqlx::query(
            "INSERT INTO noctis_network_item_history
                (legacy_id, guild_id, monitor_id, source_id, item_key, external_id, title, url,
                 published_at_epoch, published_earliest_epoch, state, post_attempts, discovered_at, last_seen_at)
             SELECT -nextval('noctis_community_runtime_id'), $1, $2, $3, $4, $5, $6, $7,
                    $8, $8, $9, 0, $10, $10
             WHERE NOT EXISTS (SELECT 1 FROM noctis_network_item_history
                   WHERE guild_id = $1 AND monitor_id = $2 AND (item_key = $4 OR url = $7))
             ON CONFLICT (guild_id, monitor_id, item_key) DO NOTHING",
        ).bind(&monitor.guild_id).bind(monitor.id).bind(source.id).bind(item_key.as_slice())
            .bind(&post.item.gid).bind(post.item.title.chars().take(256).collect::<String>())
            .bind(post.url.as_str()).bind(published).bind(state).bind(jiff_sqlx::Timestamp::from(now))
            .execute(&mut *tx).await?;
    }
    sqlx::query(
        "INSERT INTO module_kv(guild_id, module_id, key, value)
         VALUES ($1, $2, $3, jsonb_build_object('watermark', $4::TIMESTAMPTZ, 'observed_at', $5::TIMESTAMPTZ))
         ON CONFLICT (guild_id, module_id, key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
    ).bind(&monitor.guild_id).bind(MODULE).bind(&key)
        .bind(jiff_sqlx::Timestamp::from(baseline.unwrap_or(now))).bind(jiff_sqlx::Timestamp::from(now))
        .execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}

async fn claim(pool: &PgPool, monitor: &Monitor, now: Timestamp) -> Result<Option<Delivery>> {
    let mut tx = pool.begin().await?;
    if !lock_monitor(&mut tx, monitor).await? {
        return Ok(None);
    }
    let now = jiff_sqlx::Timestamp::from(now);
    let row = sqlx::query_as(
        "WITH candidates AS (
             SELECT i.legacy_id, s.source_label
             FROM noctis_network_item_history i JOIN noctis_network_sources s
               ON (s.guild_id, s.monitor_id, s.legacy_id) = (i.guild_id, i.monitor_id, i.source_id)
             WHERE i.guild_id = $1 AND i.monitor_id = $2 AND i.legacy_id < 0
               AND i.state = 'pending' AND s.enabled AND s.source_type = 'steam_news'
               AND i.published_at_epoch <= EXTRACT(EPOCH FROM $4::TIMESTAMPTZ)
               AND i.published_earliest_epoch >= EXTRACT(EPOCH FROM $4::TIMESTAMPTZ) - $5
             ORDER BY i.published_at_epoch, i.legacy_id DESC
             LIMIT CASE WHEN (
                 SELECT count(*) FROM noctis_network_item_history
                 WHERE guild_id = $1 AND monitor_id = $2 AND legacy_id < 0
                   AND delivery_started_at > $4::TIMESTAMPTZ - INTERVAL '5 minutes'
             ) < $6 THEN 1 ELSE 0 END
         )
         UPDATE noctis_network_item_history i
         SET state = 'delivering', post_attempts = post_attempts + 1,
             delivery_channel_id = $3, delivery_started_at = $4
         FROM candidates c WHERE i.legacy_id = c.legacy_id
         RETURNING i.legacy_id AS id, c.source_label, i.title, i.url",
    )
    .bind(&monitor.guild_id)
    .bind(monitor.id)
    .bind(&monitor.channel_id)
    .bind(now)
    .bind(48 * 60 * MINUTE)
    .bind(i64::from(monitor.limit))
    .fetch_optional(&mut *tx)
    .await?;
    // Reserve just the next message so a crash leaves unattempted items pending.
    tx.commit().await?;
    Ok(row)
}

async fn dispatch<F, Fut>(
    pool: &PgPool,
    monitor: &Monitor,
    now: Timestamp,
    mut send: F,
) -> Result<()>
where
    F: FnMut(CreateMessage) -> Fut + Send,
    Fut: Future<Output = Option<String>> + Send,
{
    while let Some(row) = claim(pool, monitor, now).await? {
        let nonce = hex::encode(network_item_key(
            "imported_steam_news",
            &format!("{}:{}:{}", monitor.guild_id, monitor.id, row.id),
            "",
        ));
        let message = CreateMessage::new()
            .nonce(Nonce::String(nonce[..24].to_owned()))
            .enforce_nonce(true)
            .allowed_mentions(CreateAllowedMentions::new())
            .embed(CreateEmbed::new().title(row.title).url(row.url).footer(
                CreateEmbedFooter::new(row.source_label.chars().take(128).collect::<String>()),
            ));
        if let Some(message) = send(message).await {
            sqlx::query(
                "UPDATE noctis_network_item_history SET state = 'posted', posted_at = NOW(), discord_message_id = $4
                 WHERE guild_id = $1 AND monitor_id = $2 AND legacy_id = $3 AND state = 'delivering'",
            ).bind(&monitor.guild_id).bind(monitor.id).bind(row.id).bind(message).execute(pool).await?;
        } else {
            tracing::warn!(
                monitor_id = monitor.id,
                item_id = row.id,
                "news delivery requires reconciliation"
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
