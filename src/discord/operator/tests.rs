use std::path::Path;

use serde_json::{Value, json};
use serenity::all::Context;

use super::{RELOAD_COMMAND, SETTINGS_ID};
use crate::{
    discord::{
        Handler, prefix,
        test_gateway::{self, APP_OWNER, GUILD, GUILD_OWNER, Gateway, OTHER_GUILD},
    },
    policy::{CommandPolicyRule, PolicyEffect, PolicyResource},
    rate_limit::RateLimitQuota,
};

fn write_script(path: &Path, command: &str, reply: &str) {
    std::fs::write(path, format!(r#"
        return {{
            manifest = {{
                id = "fixture", name = "Fixture", version = "1.0.0",
                description = "Fixture module", category = "utility",
                commands = {{{{name = "{command}", description = "Read fixture"}}}}
            }},
            on_command = function() return {{{{type = "reply", content = "{reply}", ephemeral = true}}}} end
        }}
    "#)).unwrap();
}

async fn dispatch(handler: &Handler, ctx: &Context, sender: &str, guild_id: &str, content: &str) {
    test_gateway::dispatch(handler, ctx, "510", sender, guild_id, content).await;
}

#[tokio::test]
async fn discord_reload_aliases_enforce_guild_policy_and_application_ownership() {
    let scripts = tempfile::tempdir().unwrap();
    let source = scripts.path().join("fixture.lua");
    write_script(&source, "fixture", "original");
    let state = test_gateway::bootstrap(scripts.path(), None).await;
    let handler = Handler::new(state.clone());

    let gateway = Gateway::start().await;
    let ctx = gateway.ctx.clone();
    let discord = &gateway.discord;

    write_script(&source, "fixture", "updated");
    dispatch(&handler, &ctx, APP_OWNER, GUILD, "!reloadscripts").await;
    prefix::set_enabled(&state.storage, GUILD, GUILD_OWNER, true)
        .await
        .unwrap();
    dispatch(&handler, &ctx, APP_OWNER, OTHER_GUILD, "!reloadlua").await;
    assert!(discord.direct_messages.lock().await.is_empty());

    dispatch(&handler, &ctx, GUILD_OWNER, GUILD, "!reloadscripts").await;
    dispatch(
        &handler,
        &ctx,
        APP_OWNER,
        GUILD,
        "!reloadscripts fixture.lua",
    )
    .await;
    dispatch(&handler, &ctx, APP_OWNER, GUILD, "!fixture").await;
    assert!(
        state
            .storage
            .list_audit_events(GUILD, 30)
            .await
            .unwrap()
            .iter()
            .all(|e| !e.event.starts_with("lua_reload"))
    );

    dispatch(&handler, &ctx, APP_OWNER, GUILD, "!reloadscripts").await;
    dispatch(&handler, &ctx, APP_OWNER, GUILD, "!fixture").await;

    {
        let mut application = discord.application.lock().await;
        application["owner"] = Value::Null;
        application["team"] =
            json!({"id": "610", "name": "Fixture", "members": [], "owner_user_id": APP_OWNER});
    }
    write_script(&source, "fixture", "team update");
    dispatch(&handler, &ctx, APP_OWNER, GUILD, "!reloadlua").await;
    dispatch(&handler, &ctx, APP_OWNER, GUILD, "!fixture").await;

    std::fs::write(&source, "invalid Lua !!!").unwrap();
    dispatch(&handler, &ctx, APP_OWNER, GUILD, "!reloadlua").await;
    write_script(&source, "renamed", "unregistered");
    dispatch(&handler, &ctx, APP_OWNER, GUILD, "!reloadscripts").await;
    dispatch(&handler, &ctx, APP_OWNER, GUILD, "!fixture").await;

    let rule = CommandPolicyRule::new_guild_rule(
        GUILD.into(),
        PolicyResource::Command {
            module_id: SETTINGS_ID.into(),
            command_name: RELOAD_COMMAND.into(),
        },
        PolicyEffect::Deny,
        0,
        GUILD_OWNER.into(),
    )
    .unwrap();
    state
        .storage
        .upsert_policy_rule(rule, Some(GUILD_OWNER))
        .await
        .unwrap();
    write_script(&source, "fixture", "must not activate");
    for name in ["!reloadlua", "!reloadscripts"] {
        dispatch(&handler, &ctx, APP_OWNER, GUILD, name).await;
    }
    state
        .rate_limiter
        .set_quota("cmd:reloadscripts", RateLimitQuota::new(1, 60));
    dispatch(&handler, &ctx, APP_OWNER, GUILD, "!reloadlua").await;
    dispatch(&handler, &ctx, APP_OWNER, GUILD, "!fixture").await;

    let replies = discord.direct_messages.lock().await.clone();
    let contents: Vec<_> = replies
        .iter()
        .map(|message| message["content"].as_str().unwrap())
        .collect();
    assert_eq!(
        &contents[..10],
        [
            "Only the Discord application owner can reload scripts.",
            "Usage: !reloadscripts",
            "original",
            "Reloaded 1 Lua modules.",
            "updated",
            "Reloaded 1 Lua modules.",
            "team update",
            "Lua reload failed. The active scripts are still in use.",
            "Command declarations changed. Restart the bot to reload and register commands.",
            "team update",
        ]
    );
    assert!(
        contents[10].starts_with("Denied by policy rule"),
        "{contents:?}"
    );
    assert_eq!(contents[10], contents[11]);
    assert!(contents[12].contains("reloadscripts"), "{contents:?}");
    assert_eq!(&contents[13..], ["team update"]);

    let audits = state.storage.list_audit_events(GUILD, 30).await.unwrap();
    let reload_audits: Vec<_> = audits
        .iter()
        .filter(|e| e.event.starts_with("lua_reload"))
        .collect();
    assert_eq!(reload_audits.len(), 8);
    assert!(
        reload_audits
            .iter()
            .all(|e| e.actor_id.as_deref() == Some(APP_OWNER) && e.module_id == SETTINGS_ID)
    );
    assert!(
        state
            .storage
            .list_audit_events(OTHER_GUILD, 30)
            .await
            .unwrap()
            .is_empty()
    );

    gateway.stop().await;
}
