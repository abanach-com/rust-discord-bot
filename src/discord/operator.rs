use anyhow::{Context as _, Result};
use serde_json::json;
use serenity::all::{Context, CurrentApplicationInfo, UserId};

use crate::{AppState, lua::LuaEngineError};

use super::{
    executor::{ActionOrigin, CommandDelivery},
    handler::command_denial,
    prefix::SETTINGS_ID,
};

pub(super) const RELOAD_COMMAND: &str = "reloadscripts";
pub(crate) const RELOAD_NAMES: &[&str] = &[RELOAD_COMMAND, "reloadlua"];

pub(super) fn is_application_owner(application: &CurrentApplicationInfo, actor: UserId) -> bool {
    application
        .owner
        .as_ref()
        .is_some_and(|owner| owner.id == actor)
        || application
            .team
            .as_ref()
            .is_some_and(|team| team.owner_user_id == actor)
}

pub(super) async fn reload_scripts(
    ctx: &Context,
    state: &AppState,
    origin: &ActionOrigin,
    delivery: &CommandDelivery<'_>,
    locale: &str,
    arguments: &str,
) -> Result<()> {
    let guild_id = origin
        .guild_id
        .context("missing reload server")?
        .to_string();
    let actor = origin.actor_id.context("missing reload actor")?;
    if let Some(reason) =
        command_denial(ctx, state, origin, SETTINGS_ID, RELOAD_COMMAND, locale).await
    {
        return delivery.reply(ctx, &reason, true).await;
    }

    match ctx.http.get_current_application_info().await {
        Ok(application) if application.id.get() == state.config.discord_application_id => {
            if !is_application_owner(&application, actor) {
                return delivery
                    .reply(
                        ctx,
                        "Only the Discord application owner can reload scripts.",
                        true,
                    )
                    .await;
            }
        }
        _ => {
            return delivery
                .reply(
                    ctx,
                    "Discord application ownership could not be verified.",
                    true,
                )
                .await;
        }
    }
    if !arguments.is_empty() {
        return delivery.reply(ctx, "Usage: !reloadscripts", true).await;
    }

    let actor_id = actor.to_string();
    if let Err(error) = state
        .storage
        .record_audit(
            Some(&guild_id),
            Some(&actor_id),
            SETTINGS_ID,
            "lua_reload_requested",
            json!({}),
        )
        .await
    {
        tracing::warn!(%error, "Could not audit Lua reload request");
        return delivery
            .reply(ctx, "Lua reload is temporarily unavailable.", true)
            .await;
    }

    let (result, response) = match state.scripts.reload_preserving_commands().await {
        Ok(count) => ("reloaded", format!("Reloaded {count} Lua modules.")),
        Err(LuaEngineError::ReloadRequiresRegistration) => (
            "registration_required",
            "Command declarations changed. Restart the bot to reload and register commands."
                .to_owned(),
        ),
        Err(LuaEngineError::Busy) => (
            "busy",
            "A Lua reload is already running. Try again shortly.".to_owned(),
        ),
        Err(error) => {
            tracing::warn!(%error, "Lua reload failed");
            (
                "failed",
                "Lua reload failed. The active scripts are still in use.".to_owned(),
            )
        }
    };
    if let Err(error) = state
        .storage
        .record_audit(
            Some(&guild_id),
            Some(&actor_id),
            SETTINGS_ID,
            "lua_reload_result",
            json!({ "result": result }),
        )
        .await
    {
        tracing::warn!(%error, result, "Could not audit Lua reload result");
    }
    delivery.reply(ctx, &response, true).await
}

#[cfg(test)]
mod tests;
