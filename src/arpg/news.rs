use anyhow::{Context as _, Result, ensure};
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
    watermark: Option<String>,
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
struct SteamNews {
    gid: String,
    title: String,
    url: String,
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

struct Post {
    item: SteamNews,
    url: Url,
    published_at: Timestamp,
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
    let sources: Vec<Source> = sqlx::query_as(
        "SELECT s.legacy_id, g.steam_app_id, s.watermark, s.game_key
         FROM arpg_network_sources s JOIN arpg_games g USING (game_key)
         WHERE s.source_key = 'steam_news' AND g.steam_app_id IS NOT NULL AND EXISTS (
             SELECT 1 FROM arpg_network_monitors m
             WHERE m.guild_id = ANY($1) AND m.enabled AND m.settings->>'game_key' = g.game_key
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
    // An opaque imported cursor needs an explicit conversion. Do not silently
    // replace it and then start publishing against a different baseline.
    read_watermark(source)?;
    let app_id = u32::try_from(source.steam_app_id)?;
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
    let response: SteamNewsResponse = serde_json::from_slice(&body)?;
    ensure!(
        response.appnews.appid == app_id,
        "Steam news app ID mismatch"
    );
    let now = Timestamp::now();
    let mut posts = response
        .appnews
        .newsitems
        .into_iter()
        .filter_map(Post::from_news)
        .filter(|post| post.published_at <= now)
        .collect::<Vec<_>>();
    posts.sort_unstable_by_key(|post| post.published_at);
    let monitors: Vec<(String, String)> = sqlx::query_as(
        "SELECT DISTINCT guild_id, channel_id FROM arpg_network_monitors
         WHERE guild_id = ANY($1) AND enabled AND settings->>'game_key' = $2
         ORDER BY guild_id, channel_id LIMIT 25",
    )
    .bind(guilds)
    .bind(&source.game_key)
    .fetch_all(pool)
    .await?;
    let mut channels = Vec::new();
    for (guild, id) in monitors {
        match discord_channel(ctx, &guild, &id).await {
            Ok(channel) if matches!(channel.kind, ChannelType::Text | ChannelType::News) => {
                channels.push(channel.id)
            }
            Ok(_) => tracing::warn!("Steam news monitor requires a text or announcement channel"),
            Err(error) => tracing::warn!(%error, "Steam news destination could not be verified"),
        }
    }
    if channels.is_empty() {
        return Ok(());
    }

    let accepted = claim_news(pool, source, &posts, now).await?;
    for (key, post) in accepted {
        let mut delivered = 0;
        for channel in &channels {
            let embed = CreateEmbed::new()
                .title(post.item.title.chars().take(256).collect::<String>())
                .url(post.url.as_str())
                .footer(serenity::all::CreateEmbedFooter::new("Steam news"));
            let message = CreateMessage::new()
                .embed(embed)
                .allowed_mentions(CreateAllowedMentions::new());
            match channel.send_message(&ctx.http, message).await {
                Ok(_) => delivered += 1,
                Err(error) => tracing::warn!(%error, "Steam news delivery failed"),
            }
        }
        sqlx::query(
            "UPDATE arpg_network_items
             SET payload = payload || jsonb_build_object('state', 'attempted', 'delivered_count', $3::INTEGER)
             WHERE source_id = $1 AND item_key = $2",
        )
        .bind(source.legacy_id).bind(key.as_slice()).bind(delivered).execute(pool).await?;
    }
    Ok(())
}

fn read_watermark(source: &Source) -> Result<Option<Timestamp>> {
    source
        .watermark
        .as_deref()
        .map(str::parse::<Timestamp>)
        .transpose()
        .context("Steam news watermark is not a UTC timestamp")
}

async fn claim_news<'a>(
    pool: &PgPool,
    source: &Source,
    posts: &'a [Post],
    now: Timestamp,
) -> Result<Vec<([u8; 32], &'a Post)>> {
    let watermark = read_watermark(source)?;

    let mut tx = pool.begin().await?;
    let current: Option<Option<String>> = sqlx::query_scalar(
        "SELECT watermark FROM arpg_network_sources WHERE legacy_id = $1 FOR UPDATE",
    )
    .bind(source.legacy_id)
    .fetch_optional(&mut *tx)
    .await?;
    if current.as_ref() != Some(&source.watermark) {
        return Ok(Vec::new());
    }

    let mut accepted = Vec::new();
    for post in posts {
        let key = network_item_key("steam_news", &post.item.gid, &post.item.url);
        let fresh = should_publish_news(watermark, post.published_at, now);
        let inserted = sqlx::query(
            "INSERT INTO arpg_network_items (source_id, item_key, payload, published_at)
             VALUES ($1, $2, $3, to_timestamp($4::BIGINT)) ON CONFLICT DO NOTHING",
        )
        .bind(source.legacy_id)
        .bind(key.as_slice())
        .bind(
            serde_json::json!({"title": post.item.title.chars().take(256).collect::<String>(),
            "url": post.url.as_str(), "state": if fresh { "claimed" } else { "baseline" }}),
        )
        .bind(post.item.date)
        .execute(&mut *tx)
        .await?;
        if fresh && inserted.rows_affected() != 0 {
            accepted.push((key, post));
        }
    }
    let next_watermark = match (watermark, posts.last()) {
        (None, _) => now,
        (Some(previous), None) => previous,
        (Some(previous), Some(post)) => previous.max(post.published_at),
    };
    sqlx::query(
        "UPDATE arpg_network_sources SET watermark = $2, polled_at = NOW() WHERE legacy_id = $1",
    )
    .bind(source.legacy_id)
    .bind(next_watermark.to_string())
    .execute(&mut *tx)
    .await?;
    // Commit the legacy identity before Discord I/O. Any uncertain prior
    // delivery stays claimed across a restart and will never replay.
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
        let mut source = Source {
            legacy_id: 5108,
            steam_app_id: 1,
            watermark: None,
            game_key: "fixture".into(),
        };
        sqlx::query("INSERT INTO arpg_games (game_key, name, steam_app_id) VALUES ($1, $2, $3)")
            .bind(&source.game_key)
            .bind("Synthetic game")
            .bind(source.steam_app_id)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO arpg_network_sources (legacy_id, game_key, source_key) VALUES ($1, $2, 'steam_news')")
            .bind(source.legacy_id).bind(&source.game_key).execute(&pool).await.unwrap();

        let post = |gid: &str, time: &str| {
            let time = time.parse::<Timestamp>().unwrap();
            Post::from_news(SteamNews {
                gid: gid.into(),
                title: "Test".into(),
                url: "https://steamcommunity.com/news/test".into(),
                date: i64::try_from(time.as_nanosecond() / 1_000_000_000).unwrap(),
            })
            .unwrap()
        };
        let observed_at = "2026-03-29T21:00:00Z".parse::<Timestamp>().unwrap();
        let old = [post("old", "2026-03-29T20:59:00Z")];
        assert!(
            claim_news(&pool, &source, &old, observed_at)
                .await
                .unwrap()
                .is_empty()
        );

        source.watermark = Some(observed_at.to_string());
        let next_poll = "2026-03-29T21:10:00Z".parse::<Timestamp>().unwrap();
        let new = [
            post("old", "2026-03-29T21:01:00Z"),
            post("new", "2026-03-29T21:02:00Z"),
        ];
        let eligible = claim_news(&pool, &source, &new, next_poll).await.unwrap();
        assert_eq!(eligible.len(), 1);
        assert_eq!(eligible[0].1.item.gid, "new");
        assert!(
            claim_news(&pool, &source, &new, next_poll)
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn rejects_off_provider_links_and_lookalike_hosts() {
        let news = |url: &str| SteamNews {
            gid: "synthetic".into(),
            title: "Test".into(),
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
