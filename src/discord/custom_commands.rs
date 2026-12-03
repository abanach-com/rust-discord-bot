use anyhow::Result;
use serde::Deserialize;
use serenity::all::{Context, CreateAllowedMentions, CreateMessage, GuildId, Message};
use sqlx::PgPool;

use crate::AppState;

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum MatchMode {
    Exact,
    Contains,
}

#[derive(Deserialize)]
struct Definition {
    enabled: bool,
    match_mode: MatchMode,
    response: String,
}

fn prefix_name(content: &str) -> Option<String> {
    let name = content.strip_prefix('!')?.split_whitespace().next()?;
    (name.len() <= 96).then(|| name.to_ascii_lowercase())
}

fn choose<'a>(
    content: &str,
    name: Option<&str>,
    commands: &'a [(String, Definition)],
) -> Option<&'a str> {
    let lower = content.to_ascii_lowercase();
    commands.iter().find_map(|(trigger, definition)| {
        let matches = match definition.match_mode {
            MatchMode::Exact => name == Some(trigger.as_str()),
            MatchMode::Contains => lower.contains(&trigger.to_ascii_lowercase()),
        };
        (matches
            && definition.enabled
            && !trigger.trim().is_empty()
            && !definition.response.trim().is_empty())
        .then_some(definition.response.as_str())
    })
}

pub(super) async fn respond(
    ctx: &Context,
    state: &AppState,
    pool: &PgPool,
    guild_id: GuildId,
    message: &Message,
) -> Result<()> {
    if message.content.trim().is_empty() {
        return Ok(());
    }
    let name = prefix_name(&message.content);
    if let Some(name) = name.as_deref()
        && state.scripts.module_for_command(name).await.is_some()
    {
        return Ok(());
    }

    let rows: Vec<(String, serde_json::Value)> = sqlx::query_as(
        "SELECT name, definition FROM custom_commands
         WHERE guild_id = $1 AND definition->'enabled' = 'true'::JSONB
           AND LENGTH(name) BETWEEN 1 AND 96
           AND LENGTH(definition->>'response') BETWEEN 1 AND 2000
           AND (definition->>'match_mode' = 'contains'
                OR (definition->>'match_mode' = 'exact' AND name = $2))
         ORDER BY (definition->>'match_mode' = 'exact') DESC, name LIMIT 26",
    )
    .bind(guild_id.to_string())
    .bind(name.as_deref())
    .fetch_all(pool)
    .await?;
    let definitions = rows
        .into_iter()
        .filter_map(|(name, value)| {
            serde_json::from_value(value)
                .ok()
                .map(|definition| (name, definition))
        })
        .collect::<Vec<_>>();
    if let Some(response) = choose(&message.content, name.as_deref(), &definitions) {
        message
            .channel_id
            .send_message(
                &ctx.http,
                CreateMessage::new()
                    .content(response)
                    .reference_message(message)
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
    fn exact_command_has_priority_and_contains_is_literal_case_insensitive() {
        let rules = [
            (
                "tip".into(),
                Definition {
                    enabled: true,
                    match_mode: MatchMode::Exact,
                    response: "exact".into(),
                },
            ),
            (
                "[tip]".into(),
                Definition {
                    enabled: true,
                    match_mode: MatchMode::Contains,
                    response: "contains".into(),
                },
            ),
        ];
        let command = "!TIP [tip]";
        assert_eq!(
            choose(command, prefix_name(command).as_deref(), &rules),
            Some("exact")
        );
        assert_eq!(choose("I saw [TIP].", None, &rules), Some("contains"));
        assert_eq!(choose("I saw tip.", None, &rules), None);
    }
}
