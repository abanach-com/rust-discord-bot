use anyhow::Result;
use serenity::all::{Context, CreateAllowedMentions, CreateMessage, GuildId, Message};
use sqlx::PgPool;

pub(super) async fn exact_response(
    pool: &PgPool,
    guild_id: &str,
    name: &str,
) -> Result<Option<String>> {
    Ok(sqlx::query_scalar(
        "SELECT definition->>'response' FROM custom_commands
         WHERE guild_id = $1 AND name = $2 AND definition->'enabled' = 'true'::JSONB
           AND definition->>'match_mode' = 'exact'
           AND jsonb_typeof(definition->'response') = 'string'
           AND LENGTH(definition->>'response') BETWEEN 1 AND 2000",
    )
    .bind(guild_id)
    .bind(name)
    .fetch_optional(pool)
    .await?
    .filter(|response: &String| !response.trim().is_empty()))
}

fn normalized_text(content: &str) -> Option<String> {
    let content = content.trim();
    (!content.is_empty() && !content.starts_with('!')).then(|| content.to_ascii_lowercase())
}

fn choose_text_response<'a>(content: &str, rules: &'a [(String, String)]) -> Option<&'a str> {
    rules.iter().find_map(|(trigger, response)| {
        (content.contains(&trigger.to_ascii_lowercase())
            && !trigger.trim().is_empty()
            && !response.trim().is_empty())
        .then_some(response.as_str())
    })
}

pub(super) async fn respond_to_text(
    ctx: &Context,
    pool: &PgPool,
    guild_id: GuildId,
    message: &Message,
) -> Result<()> {
    let Some(text) = normalized_text(&message.content) else {
        return Ok(());
    };
    let rows = sqlx::query_as(
        "SELECT name, definition->>'response' FROM custom_commands
         WHERE guild_id = $1 AND definition->'enabled' = 'true'::JSONB
           AND definition->>'match_mode' = 'contains'
           AND jsonb_typeof(definition->'response') = 'string'
           AND LENGTH(name) BETWEEN 1 AND 96
           AND LENGTH(definition->>'response') BETWEEN 1 AND 2000
         ORDER BY name LIMIT 26",
    )
    .bind(guild_id.to_string())
    .fetch_all(pool)
    .await?;
    if let Some(response) = choose_text_response(&text, &rows) {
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
    fn text_triggers_cannot_consume_a_denied_command() {
        let rules = [("tip".into(), "matched".into())];
        let text = normalized_text("Read this TIP").unwrap();
        assert_eq!(choose_text_response(&text, &rules), Some("matched"));
        assert_eq!(normalized_text(" !tip"), None);
        assert_eq!(normalized_text("!price tip"), None);
        assert_eq!(normalized_text(" "), None);
    }
}
