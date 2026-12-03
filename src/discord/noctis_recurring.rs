//! Community effects for the central Noctis recurring supervisor.

mod blessing;
mod cleanup;

use anyhow::{Result, ensure};
use serenity::{
    all::{Cache, Channel, GuildChannel, Http, ShardId, ShardManager},
    gateway::ConnectionStage,
};
use sqlx::{Postgres, Transaction};

use crate::datetime::Timestamp;

use super::{noctis_community::snowflake, noctis_xp};

pub(crate) use blessing::confirm_blessing;
pub use blessing::{BlessingOutcome, reconcile_blessing};

/// Discord state for a running client. The scheduler must supply a client
/// responsible for all shards and must only enable this after cutover.
pub struct CommunityDiscord<'a> {
    pub cache: &'a Cache,
    pub http: &'a Http,
    gateway: Gateway<'a>,
}

enum Gateway<'a> {
    Live(&'a ShardManager),
    #[cfg(test)]
    Fixture(&'a std::sync::atomic::AtomicBool),
}

impl<'a> CommunityDiscord<'a> {
    pub(crate) fn new(cache: &'a Cache, http: &'a Http, shards: &'a ShardManager) -> Self {
        Self {
            cache,
            http,
            gateway: Gateway::Live(shards),
        }
    }

    #[cfg(test)]
    pub(crate) fn for_fixture(
        cache: &'a Cache,
        http: &'a Http,
        connected: &'a std::sync::atomic::AtomicBool,
    ) -> Self {
        Self {
            cache,
            http,
            gateway: Gateway::Fixture(connected),
        }
    }

    pub async fn daily_blessing(
        &self,
        pool: &sqlx::PgPool,
        guild: &str,
        due_at: Timestamp,
        now: Timestamp,
    ) -> Result<BlessingOutcome> {
        blessing::run(self, pool, guild, due_at, now).await
    }

    /// The caller commits both this effect and the next runtime deadline in
    /// the same transaction. An overdue poll samples one current minute.
    pub async fn voice_tick(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        kind: VoiceTick,
        guild: &str,
    ) -> Result<()> {
        self.ensure_ready().await?;
        let occupants = {
            let id = serenity::all::GuildId::new(snowflake(guild)?);
            let live = self
                .cache
                .guild(id)
                .ok_or_else(|| anyhow::anyhow!("voice guild cache unavailable"))?;
            noctis_xp::live_occupants(&live)
        };
        apply_voice(tx, kind, guild, &occupants).await
    }

    pub(crate) async fn ensure_ready(&self) -> Result<()> {
        let connected = match self.gateway {
            Gateway::Live(shards) => {
                let count = self.cache.shard_count();
                let runners = shards.runners.lock().await;
                count > 0
                    && (0..count).all(|id| {
                        runners
                            .get(&ShardId(id))
                            .is_some_and(|runner| runner.stage == ConnectionStage::Connected)
                    })
            }
            #[cfg(test)]
            Gateway::Fixture(connected) => connected.load(std::sync::atomic::Ordering::SeqCst),
        };
        ensure!(
            connected && self.cache.unavailable_guilds().iter().next().is_none(),
            "Discord gateway state is not ready"
        );
        Ok(())
    }

    async fn channel(&self, guild: &str, channel: &str) -> Result<GuildChannel> {
        verified_channel(self.http, guild, channel).await
    }
}

async fn verified_channel(http: &Http, guild: &str, channel: &str) -> Result<GuildChannel> {
    let channel = http.get_channel(snowflake(channel)?.into()).await?;
    let Channel::Guild(channel) = channel else {
        anyhow::bail!("expected a Discord guild channel");
    };
    ensure!(
        channel.guild_id.get() == snowflake(guild)?,
        "Discord channel is outside the configured guild"
    );
    Ok(channel)
}

#[derive(Clone, Copy)]
pub enum VoiceTick {
    Xp,
    Affinity,
}

async fn apply_voice(
    tx: &mut Transaction<'_, Postgres>,
    kind: VoiceTick,
    guild: &str,
    occupants: &noctis_xp::Occupants,
) -> Result<()> {
    if occupants.is_empty() {
        return Ok(());
    }

    match kind {
        VoiceTick::Xp => {
            if let Some(rate) = noctis_xp::voice_rate(&mut **tx, guild)
                .await?
                .filter(|r| *r > 0)
            {
                noctis_xp::apply_xp(tx, guild, rate, occupants).await?;
            }
        }
        VoiceTick::Affinity => {
            let enabled = sqlx::query_scalar(
                "SELECT COALESCE((
                     SELECT config->'voice_affinity_enabled' = 'true'::JSONB
                     FROM guild_module_settings WHERE guild_id = $1
                       AND module_id IN ('progression', 'levels') AND enabled
                       AND config ? 'voice_affinity_enabled'
                     ORDER BY (module_id = 'progression') DESC LIMIT 1
                 ), FALSE)",
            )
            .bind(guild)
            .fetch_one(&mut **tx)
            .await?;
            if enabled {
                noctis_xp::apply_affinity(tx, guild, occupants).await?;
            }
        }
    }
    Ok(())
}

/// A paused or exhausted takeover row still owns its scope.
pub(super) async fn native_owns<'a>(
    executor: impl sqlx::PgExecutor<'a>,
    kind: &str,
    guild: &str,
) -> Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT NOT EXISTS (
             SELECT 1 FROM noctis_recurring_runtime r
             WHERE r.job_kind = $1 AND r.scope_guild_id = $2
         )",
    )
    .bind(kind)
    .bind(guild)
    .fetch_one(executor)
    .await?)
}

/// Serialize activation against the old writer for that kind. Holding a
/// shared transaction lock until the native effect ends closes the handoff race.
pub(super) async fn native_gate(
    tx: &mut Transaction<'_, Postgres>,
    kind: &str,
    guild: &str,
) -> Result<bool> {
    sqlx::query(
        "SELECT pg_advisory_xact_lock_shared(hashtextextended('noctis:takeover:' || $1 || ':' || $2, 0))",
    )
    .bind(kind)
    .bind(guild)
    .execute(&mut **tx)
    .await?;
    native_owns(&mut **tx, kind, guild).await
}

pub(crate) async fn lock_takeover(
    tx: &mut Transaction<'_, Postgres>,
    kind: &str,
    guild: &str,
) -> Result<()> {
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('noctis:takeover:' || $1 || ':' || $2, 0))",
    )
    .bind(kind)
    .bind(guild)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests;
