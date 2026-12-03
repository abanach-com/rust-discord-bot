use std::{
    future::Future,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tokio::sync::watch;

use anyhow::{Result, ensure};
use serenity::all::{Channel, ChannelId, Context, GuildChannel, GuildId};
use sqlx::PgPool;
use tokio::time::MissedTickBehavior;

use crate::{arpg, storage::Storage};

use super::{daily_blessing, noctis_xp, probot_log, tempvoice, tempvoice_acl};

pub(super) struct Runtime {
    pub pool: PgPool,
    shutdown: watch::Receiver<bool>,
    started: AtomicBool,
    scope: Option<GuildId>,
}

impl Runtime {
    pub fn new(pool: PgPool, shutdown: watch::Receiver<bool>, scope: Option<GuildId>) -> Self {
        Self {
            pool,
            shutdown,
            started: AtomicBool::new(false),
            scope,
        }
    }

    pub fn allows(&self, guild: GuildId) -> bool {
        self.scope.is_none_or(|dev_guild| guild == dev_guild)
    }

    pub fn start(&self, ctx: &Context) {
        if self.started.swap(true, Ordering::Relaxed) {
            return;
        }
        let ctx = ctx.clone();
        let pool = self.pool.clone();
        let mut shutdown = self.shutdown.clone();
        let scope = self.scope;
        tokio::spawn(async move {
            tokio::select! {
                _ = shutdown.changed() => {}
                _ = run(ctx, pool, scope) => {}
            }
        });
    }
}

pub(super) async fn migration_pool(storage: &Storage) -> Result<Option<PgPool>> {
    if !crate::storage::community_progression::enabled() {
        return Ok(None);
    }
    let Storage::Postgres(store) = storage else {
        return Ok(None);
    };
    let pool = store.pool();
    let ready: bool = sqlx::query_scalar(
        "SELECT to_regclass('logging_settings') IS NOT NULL
            AND to_regclass('temp_voice_creators') IS NOT NULL
            AND to_regclass('member_xp_details') IS NOT NULL
            AND to_regclass('daily_blessing_config') IS NOT NULL
            AND to_regclass('arpg_steam_discord_monitors') IS NOT NULL",
    )
    .fetch_one(pool)
    .await?;
    ensure!(
        ready,
        "Noctis community requires the M-03 PostgreSQL schema"
    );
    Ok(Some(pool.clone()))
}

pub(crate) fn snowflake(value: &str) -> Result<u64> {
    let id = value.parse::<u64>()?;
    ensure!(
        id > 0 && id.to_string() == value,
        "invalid Discord snowflake"
    );
    Ok(id)
}

pub(crate) async fn discord_channel(
    ctx: &Context,
    guild_id: &str,
    channel_id: &str,
) -> Result<GuildChannel> {
    let channel = ChannelId::new(snowflake(channel_id)?);
    let Channel::Guild(channel) = channel.to_channel(&ctx.http).await? else {
        anyhow::bail!("expected a guild channel");
    };
    ensure!(
        channel.guild_id.get() == snowflake(guild_id)?,
        "channel belongs to another guild"
    );
    Ok(channel)
}

async fn repeat<F, Fut>(interval: Duration, mut operation: F, label: &'static str)
where
    F: FnMut() -> Fut + Send,
    Fut: Future<Output = Result<()>> + Send,
{
    let mut timer = tokio::time::interval(interval);
    timer.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        timer.tick().await;
        warn_if_failed(operation(), label).await;
    }
}

pub(super) async fn warn_if_failed(
    operation: impl Future<Output = Result<()>>,
    label: &'static str,
) {
    if let Err(error) = operation.await {
        tracing::warn!(%error, operation = label, "Noctis community operation failed");
    }
}

pub(crate) fn guilds(ctx: &Context, scope: Option<GuildId>) -> Vec<GuildId> {
    ctx.cache
        .guilds()
        .into_iter()
        .filter(|guild| scope.is_none_or(|dev_guild| *guild == dev_guild))
        .collect()
}

#[cfg(test)]
pub(crate) async fn test_pool() -> PgPool {
    use std::str::FromStr;
    let url = std::env::var("M05_TEST_DATABASE_URL").expect("set the M-05 fixture URL");
    let options = sqlx::postgres::PgConnectOptions::from_str(&url).unwrap();
    assert_eq!(options.get_host(), "127.0.0.1");
    assert_eq!(options.get_database(), Some("m05_community_fixture"));
    sqlx::postgres::PgPoolOptions::new()
        .max_connections(2)
        .connect_with(options)
        .await
        .unwrap()
}

async fn run(ctx: Context, pool: PgPool, scope: Option<GuildId>) {
    let minute = Duration::from_secs(60);
    let steam_interval = Duration::from_secs(300);
    let steam = async {
        let client = match arpg::steam::client() {
            Ok(client) => client,
            Err(error) => {
                tracing::warn!(%error, "could not start the Steam monitor");
                return;
            }
        };
        tokio::join!(
            repeat(
                steam_interval,
                || arpg::steam::tick(&ctx, &pool, &client, scope),
                "steam"
            ),
            repeat(
                steam_interval,
                || arpg::news::tick(&ctx, &pool, &client, scope),
                "steam_news"
            ),
        );
    };
    tokio::join!(
        repeat(
            minute,
            || daily_blessing::tick(&ctx, &pool, scope),
            "daily_blessing"
        ),
        repeat(minute, || noctis_xp::tick(&ctx, &pool, scope), "voice_xp"),
        repeat(
            minute,
            || tempvoice::cleanup(&ctx, &pool, scope),
            "tempvoice_cleanup"
        ),
        repeat(
            minute,
            || probot_log::expire_archive(&pool, scope),
            "archive_expiry"
        ),
        repeat(
            minute,
            || tempvoice_acl::tick(&ctx, &pool, scope),
            "tempvoice_acl"
        ),
        steam,
    );
}
