use anyhow::{Result, ensure};
use jiff::Timestamp;
use serde::Deserialize;
use serenity::all::{ChannelType, Context, CreateAllowedMentions, CreateEmbed, CreateMessage};
use sqlx::PgPool;
use url::Url;

use crate::discord::noctis_community::{discord_channel, guilds};

use super::{network_item_key, should_publish_news};

const STEAM_NEWS: &str = "https://api.steampowered.com/ISteamNews/GetNewsForApp/v2/";

#[derive(sqlx::FromRow)]
struct Source {
    legacy_id: i64,
    steam_app_id: i64,
    game_key: String,
}

#[derive(Deserialize)]
struct SteamNewsResponse {
    appnews: AppNews,
}

#[derive(Deserialize)]
struct AppNews {
    appid: u32,
    newsitems: Vec<SteamNews>,
}

#[derive(Deserialize)]
pub(super) struct SteamNews {
    pub(super) gid: String,
    pub(super) title: String,
    pub(super) url: String,
    #[serde(default)]
    pub(super) author: String,
    date: i64,
}

impl SteamNews {
    fn validated_url(&self) -> Option<Url> {
        let url = Url::parse(&self.url).ok()?;
        (self.url.len() <= 1500
            && url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none()
            && url.port().is_none()
            && matches!(
                url.host_str(),
                Some("store.steampowered.com" | "steamcommunity.com" | "www.steamcommunity.com")
            ))
        .then_some(url)
    }
}

pub(super) struct Post {
    pub(super) item: SteamNews,
    pub(super) url: Url,
    pub(super) published_at: Timestamp,
}

impl Post {
    fn from_news(item: SteamNews) -> Option<Self> {
        let url = item.validated_url()?;
        let published_at = Timestamp::from_second(item.date).ok()?;
        (!item.title.trim().is_empty() && item.gid.len() <= 128).then_some(Self {
            item,
            url,
            published_at,
        })
    }
}

pub(crate) async fn tick(
    ctx: &Context,
    pool: &PgPool,
    client: &reqwest::Client,
    scope: Option<serenity::all::GuildId>,
) -> Result<()> {
    let guilds = guilds(ctx, scope)
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    if let Err(error) = super::imported_news::tick(ctx, pool, client, &guilds).await {
        tracing::warn!(%error, "could not load imported news monitors");
    }
    let sources: Vec<Source> = sqlx::query_as(
        "SELECT s.legacy_id, g.steam_app_id, s.game_key
         FROM arpg_network_sources s JOIN arpg_games g USING (game_key)
         WHERE s.source_key = 'steam_news' AND g.steam_app_id IS NOT NULL AND EXISTS (
             SELECT 1 FROM arpg_network_monitors m
             WHERE m.guild_id = ANY($1) AND m.enabled AND m.legacy_enabled IS NULL AND m.settings->>'game_key' = g.game_key
         )
         ORDER BY s.polled_at NULLS FIRST, s.legacy_id LIMIT 20",
    )
    .bind(&guilds)
    .fetch_all(pool)
    .await?;
    for source in sources {
        if let Err(error) = process_source(ctx, pool, client, &source, &guilds).await {
            tracing::warn!(source_id = source.legacy_id, %error, "Steam news poll failed");
        }
    }
    Ok(())
}

async fn process_source(
    ctx: &Context,
    pool: &PgPool,
    client: &reqwest::Client,
    source: &Source,
    guilds: &[String],
) -> Result<()> {
    let app_id = u32::try_from(source.steam_app_id)?;
    let now = Timestamp::now();
    let posts = fetch_posts(client, app_id, now).await?;
    let monitors: Vec<Monitor> = sqlx::query_as(
        "SELECT guild_id, legacy_id AS id, channel_id FROM arpg_network_monitors
         WHERE guild_id = ANY($1) AND enabled AND legacy_enabled IS NULL AND settings->>'game_key' = $2
         ORDER BY guild_id, legacy_id",
    )
    .bind(guilds)
    .bind(&source.game_key)
    .fetch_all(pool)
    .await?;
    for monitor in monitors {
        if let Err(error) = process_monitor(ctx, pool, source, &monitor, &posts, now).await {
            tracing::warn!(monitor_id = monitor.id, %error, "Steam news monitor failed");
        }
    }
    sqlx::query("UPDATE arpg_network_sources SET polled_at = NOW() WHERE legacy_id = $1")
        .bind(source.legacy_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub(super) async fn fetch_posts(
    client: &reqwest::Client,
    app_id: u32,
    now: Timestamp,
) -> Result<Vec<Post>> {
    let mut response = client
        .get(format!("{STEAM_NEWS}?appid={app_id}&count=20&maxlength=1"))
        .send()
        .await?
        .error_for_status()?;
    ensure!(
        response.status() == reqwest::StatusCode::OK,
        "unexpected Steam news response"
    );
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            body.len() + chunk.len() <= 256 * 1024,
            "Steam news response exceeds its size limit"
        );
        body.extend_from_slice(&chunk);
    }
    decode_posts(&body, app_id, now)
}

pub(super) fn decode_posts(body: &[u8], app_id: u32, now: Timestamp) -> Result<Vec<Post>> {
    let response: SteamNewsResponse = serde_json::from_slice(body)?;
    ensure!(
        response.appnews.appid == app_id,
        "Steam news app ID mismatch"
    );
    let mut posts = response
        .appnews
        .newsitems
        .into_iter()
        .filter_map(Post::from_news)
        .filter(|post| post.published_at <= now)
        .collect::<Vec<_>>();
    posts.sort_unstable_by_key(|post| post.published_at);
    Ok(posts)
}

#[derive(sqlx::FromRow)]
struct Monitor {
    guild_id: String,
    id: i64,
    channel_id: String,
}

async fn process_monitor(
    ctx: &Context,
    pool: &PgPool,
    source: &Source,
    monitor: &Monitor,
    posts: &[Post],
    now: Timestamp,
) -> Result<()> {
    let channel = discord_channel(ctx, &monitor.guild_id, &monitor.channel_id).await?;
    ensure!(
        matches!(channel.kind, ChannelType::Text | ChannelType::News),
        "Steam news monitor requires a text or announcement channel"
    );
    for post in claim_news(pool, source.legacy_id, monitor, posts, now).await? {
        let embed = CreateEmbed::new()
            .title(post.item.title.chars().take(256).collect::<String>())
            .url(post.url.as_str())
            .footer(serenity::all::CreateEmbedFooter::new("Steam news"));
        let message = CreateMessage::new()
            .embed(embed)
            .allowed_mentions(CreateAllowedMentions::new());
        if let Err(error) = channel.id.send_message(&ctx.http, message).await {
            tracing::warn!(monitor_id = monitor.id, %error, "Steam news delivery failed");
        }
    }
    Ok(())
}

async fn claim_news<'a>(
    pool: &PgPool,
    source: i64,
    monitor: &Monitor,
    posts: &'a [Post],
    now: Timestamp,
) -> Result<Vec<&'a Post>> {
    let mut tx = pool.begin().await?;
    let inserted = sqlx::query(
        "INSERT INTO arpg_monitor_source_cursors
             (guild_id, monitor_id, source_id, initialized_at, watermark_at)
         VALUES ($1, $2, $3, $4, $4) ON CONFLICT DO NOTHING",
    )
    .bind(&monitor.guild_id)
    .bind(monitor.id)
    .bind(source)
    .bind(jiff_sqlx::Timestamp::from(now))
    .execute(&mut *tx)
    .await?;
    let baseline = inserted.rows_affected() != 0;
    let previous: jiff_sqlx::Timestamp = sqlx::query_scalar(
        "SELECT watermark_at FROM arpg_monitor_source_cursors
         WHERE guild_id = $1 AND monitor_id = $2 AND source_id = $3 FOR UPDATE",
    )
    .bind(&monitor.guild_id)
    .bind(monitor.id)
    .bind(source)
    .fetch_one(&mut *tx)
    .await?;

    let mut accepted = Vec::new();
    let mut next = previous.to_jiff();
    for post in posts.iter().filter(|post| post.published_at <= now) {
        next = next.max(post.published_at);
        let key = network_item_key("steam_news", &post.item.gid, &post.item.url);
        let inserted = sqlx::query(
            "INSERT INTO arpg_monitor_seen_items (guild_id, monitor_id, item_key)
             VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
        )
        .bind(&monitor.guild_id)
        .bind(monitor.id)
        .bind(key.as_slice())
        .execute(&mut *tx)
        .await?;
        if !baseline
            && inserted.rows_affected() != 0
            && should_publish_news(Some(previous.to_jiff()), post.published_at, now)
        {
            accepted.push(post);
        }
    }
    sqlx::query(
        "UPDATE arpg_monitor_source_cursors SET watermark_at = $4
         WHERE guild_id = $1 AND monitor_id = $2 AND source_id = $3",
    )
    .bind(&monitor.guild_id)
    .bind(monitor.id)
    .bind(source)
    .bind(jiff_sqlx::Timestamp::from(next))
    .execute(&mut *tx)
    .await?;
    // Claim before Discord I/O. An ambiguous delivery cannot replay after restart.
    tx.commit().await?;
    Ok(accepted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "requires the isolated M-05 PostgreSQL fixture"]
    async fn database_news_resumes_after_watermark_without_replaying_known_items() {
        let pool = crate::discord::noctis_community::test_pool().await;
        let monitor = |id| Monitor {
            guild_id: "5108".into(),
            id,
            channel_id: "12".into(),
        };
        let existing = monitor(1);
        let added = monitor(2);
        let post = |gid: &str, time: &str| {
            let time = time.parse::<Timestamp>().unwrap();
            Post::from_news(SteamNews {
                gid: gid.into(),
                title: "Test".into(),
                author: String::new(),
                url: "https://steamcommunity.com/news/test".into(),
                date: i64::try_from(time.as_nanosecond() / 1_000_000_000).unwrap(),
            })
            .unwrap()
        };
        let observed_at = "2026-03-29T21:00:00Z".parse::<Timestamp>().unwrap();
        let old = [post("old", "2026-03-29T20:59:00Z")];
        assert!(
            claim_news(&pool, 3, &existing, &old, observed_at)
                .await
                .unwrap()
                .is_empty()
        );

        let next_poll = "2026-03-29T21:10:00Z".parse::<Timestamp>().unwrap();
        let new = [
            post("old", "2026-03-29T21:01:00Z"),
            post("new", "2026-03-29T21:02:00Z"),
        ];
        let eligible = claim_news(&pool, 3, &existing, &new, next_poll)
            .await
            .unwrap();
        assert_eq!(
            eligible
                .iter()
                .map(|p| p.item.gid.as_str())
                .collect::<Vec<_>>(),
            ["new"]
        );
        assert!(
            claim_news(&pool, 3, &existing, &new, next_poll)
                .await
                .unwrap()
                .is_empty()
        );
        assert!(
            claim_news(&pool, 3, &added, &new, next_poll)
                .await
                .unwrap()
                .is_empty()
        );

        let latest = [post("latest", "2026-03-29T21:11:00Z")];
        let now = "2026-03-29T21:12:00Z".parse().unwrap();
        assert_eq!(
            claim_news(&pool, 3, &existing, &latest, now)
                .await
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            claim_news(&pool, 3, &added, &latest, now)
                .await
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn rejects_off_provider_links_and_lookalike_hosts() {
        let news = |url: &str| SteamNews {
            gid: "synthetic".into(),
            title: "Test".into(),
            author: String::new(),
            url: url.into(),
            date: 1,
        };
        assert!(
            news("https://steamcommunity.com/news/test")
                .validated_url()
                .is_some()
        );
        assert!(
            news("https://steamcommunity.com.example.test/news")
                .validated_url()
                .is_none()
        );
        assert!(
            news("https://steamcommunity.com@example.test/news")
                .validated_url()
                .is_none()
        );
        assert!(
            news("http://steamcommunity.com/news")
                .validated_url()
                .is_none()
        );
    }
}
