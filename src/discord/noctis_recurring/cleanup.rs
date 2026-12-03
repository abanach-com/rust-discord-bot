use anyhow::{Result, ensure};
use serenity::{
    all::{ChannelType, GuildId},
    async_trait,
};
use sqlx::{Postgres, Transaction};

use crate::datetime::Timestamp;

use super::{CommunityDiscord, snowflake};

#[derive(sqlx::FromRow)]
struct Policy {
    guild_id: Option<String>,
    interval_seconds: i32,
    age_seconds: i32,
    batch_size: i64,
}

#[derive(sqlx::FromRow)]
struct Room {
    guild_id: String,
    channel_id: String,
    text_channel_id: Option<String>,
}

#[async_trait]
trait Rooms: Sync {
    async fn remove(&self, guild: &str, channel: &str, kind: ChannelType) -> Result<bool>;
}

#[async_trait]
impl Rooms for CommunityDiscord<'_> {
    async fn remove(&self, guild: &str, channel: &str, kind: ChannelType) -> Result<bool> {
        let room = match self.channel(guild, channel).await {
            Ok(room) => room,
            Err(error) if unknown_channel(&error) => return Ok(true),
            Err(error) => return Err(error),
        };
        ensure!(
            room.kind == kind,
            "TempVoice cleanup channel type does not match"
        );
        self.ensure_ready().await?;
        {
            let Some(live) = self.cache.guild(room.guild_id) else {
                return Ok(false);
            };
            if !live.channels.contains_key(&room.id)
                || (kind == ChannelType::Voice
                    && live
                        .voice_states
                        .values()
                        .any(|state| state.channel_id == Some(room.id)))
            {
                return Ok(false);
            }
        }

        // A DELETE that reached Discord before a lost response is resolved by
        // the next GET of the same, immutable snowflake.
        match room.id.delete(self.http).await {
            Ok(_) => Ok(true),
            Err(error) if super::super::tempvoice::is_unknown_channel(&error) => Ok(true),
            Err(error) => Err(error.into()),
        }
    }
}

fn unknown_channel(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<serenity::Error>()
        .is_some_and(super::super::tempvoice::is_unknown_channel)
}

type Occupied = Vec<(String, Vec<String>)>;

impl CommunityDiscord<'_> {
    /// Returns the staged recurrence interval for the supervisor. The claim
    /// and tracking-row cleanup share the caller's transaction.
    pub async fn tempvoice_cleanup(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        now: Timestamp,
    ) -> Result<i64> {
        self.ensure_ready().await?;
        let occupied = self
            .cache
            .guilds()
            .into_iter()
            .filter_map(|id| {
                let guild = self.cache.guild(id)?;
                let channels = guild
                    .voice_states
                    .values()
                    .filter_map(|state| state.channel_id)
                    .map(|channel| channel.to_string())
                    .collect::<Vec<_>>();
                Some((id.to_string(), channels))
            })
            .collect::<Occupied>();
        cleanup(tx, now, &occupied, self).await
    }
}

async fn cleanup(
    tx: &mut Transaction<'_, Postgres>,
    now: Timestamp,
    occupied: &Occupied,
    discord: &impl Rooms,
) -> Result<i64> {
    let policy: Policy = sqlx::query_as(
        "SELECT guild_id, GREATEST(COALESCE(interval_seconds, 300), 60) AS interval_seconds,
                GREATEST(COALESCE(age_seconds, 600), 60) AS age_seconds,
                LEAST(GREATEST(COALESCE(batch_size, 25), 1), 100)::BIGINT AS batch_size
         FROM noctis_recurring_schedules WHERE job_kind = 'tempvoice_cleanup'",
    )
    .fetch_one(&mut **tx)
    .await?;

    if let Some(guild) = &policy.guild_id {
        let guild_id = GuildId::new(snowflake(guild)?);
        ensure!(
            occupied.iter().any(|(id, _)| id == &guild_id.to_string()),
            "TempVoice cleanup guild is unavailable"
        );
    }
    let mut verified_guilds = Vec::new();
    for (guild, in_use) in occupied {
        if policy
            .guild_id
            .as_ref()
            .is_some_and(|target| target != guild)
        {
            continue;
        }
        verified_guilds.push(guild);
        sqlx::query(
            "UPDATE temp_voice_channels SET last_empty_at = CASE
                    WHEN channel_id = ANY($2) THEN NULL ELSE $3 END,
                    expires_at = CASE WHEN channel_id = ANY($2) THEN NULL ELSE expires_at END
             WHERE guild_id = $1 AND ((channel_id = ANY($2)) = (last_empty_at IS NOT NULL)
                    OR (channel_id = ANY($2) AND expires_at IS NOT NULL))",
        )
        .bind(guild)
        .bind(in_use)
        .bind(now)
        .execute(&mut **tx)
        .await?;
    }

    let rooms: Vec<Room> = sqlx::query_as(
        "SELECT r.guild_id, r.channel_id, t.text_channel_id FROM temp_voice_channels r
         LEFT JOIN temp_voice_text_chats t ON t.guild_id = r.guild_id AND t.voice_channel_id = r.channel_id
         WHERE r.guild_id = ANY($1) AND r.last_empty_at <= $2::TIMESTAMPTZ - make_interval(secs => $3)
           AND (r.expires_at IS NULL OR r.expires_at <= $2)
         ORDER BY r.last_empty_at, r.guild_id, r.channel_id LIMIT $4 FOR UPDATE OF r",
    )
    .bind(verified_guilds).bind(now).bind(f64::from(policy.age_seconds)).bind(policy.batch_size)
    .fetch_all(&mut **tx).await?;

    for room in rooms {
        if !discord
            .remove(&room.guild_id, &room.channel_id, ChannelType::Voice)
            .await?
        {
            continue;
        }
        if let Some(text) = &room.text_channel_id {
            ensure!(
                discord
                    .remove(&room.guild_id, text, ChannelType::Text)
                    .await?,
                "TempVoice companion channel could not be verified"
            );
        }
        sqlx::query("DELETE FROM temp_voice_channels WHERE guild_id = $1 AND channel_id = $2")
            .bind(room.guild_id)
            .bind(room.channel_id)
            .execute(&mut **tx)
            .await?;
    }
    Ok(i64::from(policy.interval_seconds))
}

#[cfg(test)]
mod tests;
