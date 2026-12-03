use std::{collections::HashMap, time::Duration};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serenity::all::{ChannelType, CreateAllowedMentions, CreateEmbed, EditChannel, EditMessage};
use sqlx::PgPool;

use crate::discord::noctis_community::{discord_channel, guilds, snowflake};

const PLAYERS_URL: &str =
    "https://api.steampowered.com/ISteamUserStats/GetNumberOfCurrentPlayers/v1/";

#[derive(Deserialize)]
struct PlayerResponse {
    response: PlayerCount,
}

#[derive(Deserialize)]
struct PlayerCount {
    result: u32,
    player_count: Option<u32>,
}

fn read_player_count(bytes: &[u8]) -> Result<u32> {
    let response: PlayerResponse = serde_json::from_slice(bytes)?;
    ensure!(
        response.response.result == 1,
        "Steam rejected the player count request"
    );
    response
        .response
        .player_count
        .context("Steam omitted the player count")
}

pub(crate) fn client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .timeout(Duration::from_secs(8))
        .build()?)
}

async fn get_player_count(client: &reqwest::Client, app_id: u32) -> Result<u32> {
    let mut response = client
        .get(format!("{PLAYERS_URL}?appid={app_id}"))
        .send()
        .await?
        .error_for_status()?;
    ensure!(
        response.status() == reqwest::StatusCode::OK,
        "unexpected Steam response status"
    );
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            body.len() + chunk.len() <= 4096,
            "Steam player count response is too large"
        );
        body.extend_from_slice(&chunk);
    }
    read_player_count(&body)
}

fn display_players(players: u32) -> String {
    let digits = players.to_string();
    let mut formatted = String::new();
    for (index, digit) in digits.bytes().enumerate() {
        if index != 0 && (digits.len() - index).is_multiple_of(3) {
            formatted.push(' ');
        }
        formatted.push(char::from(digit));
    }
    formatted
}

#[derive(sqlx::FromRow)]
struct Monitor {
    guild_id: String,
    game_key: String,
    name: String,
    steam_app_id: i64,
    channel_id: String,
    panel_message_id: Option<String>,
    panel_channel_id: Option<String>,
}

pub(crate) async fn tick(
    ctx: &serenity::all::Context,
    pool: &PgPool,
    client: &reqwest::Client,
    scope: Option<serenity::all::GuildId>,
) -> Result<()> {
    for guild in guilds(ctx, scope) {
        let rows: Vec<Monitor> = sqlx::query_as(
            "SELECT m.guild_id, g.game_key, g.name, g.steam_app_id, m.channel_id,
                    m.panel_message_id, m.settings->>'panel_channel_id' AS panel_channel_id
             FROM arpg_steam_discord_monitors m
             JOIN arpg_games g USING (game_key)
             WHERE m.guild_id = $1 AND m.enabled AND g.steam_app_id IS NOT NULL
             ORDER BY m.legacy_id LIMIT 25",
        )
        .bind(guild.to_string())
        .fetch_all(pool)
        .await?;

        let mut counts = HashMap::new();
        for row in rows {
            let Ok(app_id) = u32::try_from(row.steam_app_id) else {
                continue;
            };
            let players = match counts.entry(app_id) {
                std::collections::hash_map::Entry::Occupied(entry) => *entry.get(),
                std::collections::hash_map::Entry::Vacant(entry) => {
                    let result = match get_player_count(client, app_id).await {
                        Ok(count) => Some(count),
                        Err(error) => {
                            tracing::warn!(app_id, %error, "Steam player count unavailable");
                            None
                        }
                    };
                    *entry.insert(result)
                }
            };
            let Some(players) = players else { continue };
            if let Err(error) = refresh_monitor(ctx, pool, &row, players).await {
                tracing::warn!(%error, "Steam monitor refresh failed");
            }
        }
    }
    Ok(())
}

async fn refresh_monitor(
    ctx: &serenity::all::Context,
    pool: &PgPool,
    row: &Monitor,
    count: u32,
) -> Result<()> {
    let channel = discord_channel(ctx, &row.guild_id, &row.channel_id).await?;
    ensure!(
        matches!(channel.kind, ChannelType::Voice | ChannelType::Stage),
        "Steam counter requires a voice channel"
    );
    let players = display_players(count);
    let name = format!("Steam : {players} online");
    if channel.name != name {
        channel
            .id
            .edit(&ctx.http, EditChannel::new().name(name))
            .await?;
    }

    sqlx::query(
        "INSERT INTO arpg_steam_player_samples (game_key, sampled_at, player_count)
         VALUES ($1, date_trunc('minute', NOW()), $2)
         ON CONFLICT DO NOTHING",
    )
    .bind(&row.game_key)
    .bind(i64::from(count))
    .execute(pool)
    .await?;

    if let Some(message) = row.panel_message_id.as_deref() {
        let panel_id = row.panel_channel_id.as_deref().unwrap_or(&row.channel_id);
        let panel = discord_channel(ctx, &row.guild_id, panel_id).await?;
        crate::discord::ensure_send_message_channel_type(panel.kind)?;
        let message = serenity::all::MessageId::new(snowflake(message)?);
        let embed = CreateEmbed::new()
            .title(row.name.chars().take(256).collect::<String>())
            .description(format!("Aktualnie przez Steam gra **{players}** graczy."));
        panel
            .id
            .edit_message(
                &ctx.http,
                message,
                EditMessage::new()
                    .embed(embed)
                    .allowed_mentions(CreateAllowedMentions::new()),
            )
            .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_steam_success_and_preserves_a_real_zero_count() {
        assert_eq!(
            read_player_count(br#"{"response":{"result":1,"player_count":0}}"#).unwrap(),
            0
        );
        assert!(read_player_count(br#"{"response":{"result":2,"player_count":0}}"#).is_err());
        assert!(read_player_count(br#"{"response":{"result":1}}"#).is_err());
        assert_eq!(display_players(2_345_678), "2 345 678");
    }
}
