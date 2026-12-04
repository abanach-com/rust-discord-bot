use super::*;
use rusty_discord_bot::policy::{CommandPolicyRule, PolicyEffect, PolicyResource};
use serenity::all::{Interaction, Permissions};

pub(super) const ACTOR: &str = "222222222222222222";
const PUBLIC: &str = "/api/v10/channels/101/messages";
const PRIVATE_DM: &str = "/api/v10/channels/301/messages";
pub(super) const FOLLOWUP: &str = "/api/v10/webhooks/999999999999999999/synthetic-interaction";

fn actor() -> Value {
    json!({"id": ACTOR, "username": "Synthetic", "discriminator": "0000", "bot": false})
}

pub(super) fn discord_message(id: &str, content: &str) -> Message {
    serde_json::from_value(json!({
        "id": id, "guild_id": "100", "channel_id": "101", "author": actor(), "content": content,
        "timestamp": "2026-01-01T00:00:00Z", "tts": false, "mention_everyone": false,
        "mentions": [], "mention_roles": [], "attachments": [], "embeds": [], "pinned": false, "type": 0,
    })).unwrap()
}

pub(super) fn string_option(name: &str, value: &str) -> Value {
    json!({"type": 3, "name": name, "value": value})
}

pub(super) fn discord_slash(
    id: &str,
    root: &str,
    leaf: Option<&str>,
    options: Vec<Value>,
) -> Interaction {
    let options = match leaf {
        Some(name) => vec![json!({"type": 1, "name": name, "options": options})],
        None => options,
    };
    let permissions = Permissions::all().bits().to_string();
    serde_json::from_value(json!({
        "type": 2, "id": id, "application_id": "91", "token": "synthetic-interaction",
        "version": 1, "guild_id": "100", "channel_id": "101", "locale": "en-US",
        "app_permissions": permissions, "entitlements": [], "attachment_size_limit": 10485760,
        "member": {"user": actor(), "roles": [], "permissions": permissions,
            "flags": 0, "deaf": false, "mute": false},
        "data": {"id": "92", "type": 1, "name": root, "options": options},
    }))
    .unwrap()
}

pub(super) async fn configure_module(
    state: &AppState,
    module_id: &str,
    enabled: bool,
    config: Value,
) {
    state
        .storage
        .update_module_settings_with_audit(UpdateModuleSettingsParams {
            guild_id: "100",
            module_id,
            enabled,
            config,
            actor_id: Some(ACTOR),
            audit_event: "synthetic_setup",
            audit_data: json!({}),
        })
        .await
        .unwrap();
}

pub(super) fn posts(calls: &[(Method, String)], path: &str) -> Vec<Value> {
    calls
        .iter()
        .filter_map(|(method, call)| {
            let (target, body) = call.split_once('|')?;
            (*method == Method::POST && target == path).then(|| serde_json::from_str(body).unwrap())
        })
        .collect()
}

fn assert_reply(body: &Value, text: &str, private: bool) {
    assert!(
        body["content"]
            .as_str()
            .is_some_and(|content| content.contains(text)),
        "{body}"
    );
    for field in ["parse", "roles", "users"] {
        assert_eq!(body["allowed_mentions"][field], json!([]), "{body}");
    }
    assert_eq!(
        body["flags"].as_u64().unwrap_or_default() & 64 != 0,
        private,
        "{body}"
    );
}

#[tokio::test]
async fn noctis_core_aliases_and_catalog_reach_the_expected_discord_delivery() {
    let (ctx, mock, shard_manager, state) = noctis_gateway_fixture().await;
    let handler = Handler::new(state.clone());
    handler
        .message(ctx.clone(), discord_message("500", "!echo prefix opt-in"))
        .await;
    assert!(posts(&mock.recorded_calls.lock().await.clone(), PUBLIC).is_empty());
    for module in ["host.command_router", "noctis_compat", "poe_economy"] {
        configure_module(&state, module, true, json!({})).await;
    }

    for (index, (prefix, root, leaf, options, expected, private)) in [
        ("!ping", "ping", None, vec![], "Pong.", true),
        (
            "!echo hello @everyone",
            "legacy",
            Some("echo"),
            vec![string_option("text", "hello @everyone")],
            "hello @everyone",
            false,
        ),
        ("!whoami", "legacy", Some("whoami"), vec![], ACTOR, true),
        (
            "!help noctis_compat",
            "legacy",
            Some("help"),
            vec![string_option("selection", "noctis_compat")],
            "/legacy echo",
            true,
        ),
        (
            "!scripts",
            "legacy",
            Some("scripts"),
            vec![],
            "noctis_compat · enabled",
            true,
        ),
        (
            "!poehelp",
            "poe",
            Some("help"),
            vec![],
            "Use /poe price",
            true,
        ),
        (
            "!poeinfo",
            "poe",
            Some("help"),
            vec![],
            "Use /poe price",
            true,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let prefix_id = (510 + index).to_string();
        let slash_id = (520 + index).to_string();
        mock.recorded_calls.lock().await.clear();
        handler
            .message(ctx.clone(), discord_message(&prefix_id, prefix))
            .await;
        handler
            .interaction_create(ctx.clone(), discord_slash(&slash_id, root, leaf, options))
            .await;
        let calls = mock.recorded_calls.lock().await.clone();
        let public = posts(&calls, PUBLIC);
        let dm = posts(&calls, PRIVATE_DM);
        let deliveries = if private {
            assert!(public.is_empty(), "{prefix} leaked to the source channel");
            let recipients = posts(&calls, "/api/v10/users/@me/channels");
            assert_eq!(recipients.len(), 1, "{prefix}: {calls:?}");
            assert_eq!(recipients[0]["recipient_id"], ACTOR);
            dm
        } else {
            assert!(dm.is_empty(), "{prefix}: {calls:?}");
            public
        };
        assert_eq!(deliveries.len(), 1, "{prefix}: {calls:?}");
        assert_reply(&deliveries[0], expected, false);
        let callback = format!("/api/v10/interactions/{slash_id}/synthetic-interaction/callback");
        let acknowledgements = posts(&calls, &callback);
        assert_eq!(acknowledgements.len(), 1, "/{root} {leaf:?}: {calls:?}");
        let acknowledgement = &acknowledgements[0];
        let followups = posts(&calls, FOLLOWUP);
        let replies = if followups.is_empty() {
            assert_eq!(acknowledgement["type"], 4);
            vec![acknowledgement["data"].clone()]
        } else {
            assert_reply(&acknowledgement["data"], "Command has been accepted.", true);
            followups
        };
        assert_eq!(replies.len(), 1, "/{root} {leaf:?}: {calls:?}");
        assert_reply(&replies[0], expected, private);
    }
    shard_manager.shutdown_all().await;
}

#[tokio::test]
async fn noctis_remindme_stores_the_same_reminder_as_the_canonical_slash_route() {
    let (ctx, _, shard_manager, state) = noctis_gateway_fixture().await;
    let handler = Handler::new(state.clone());
    configure_module(&state, "host.command_router", true, json!({})).await;
    configure_module(&state, "scheduler", true, json!({})).await;

    let before_creation = Timestamp::now();
    handler
        .message(
            ctx.clone(),
            discord_message("600", "!remindme 90 Prefix reminder"),
        )
        .await;
    handler
        .interaction_create(
            ctx.clone(),
            discord_slash(
                "601",
                "remind",
                None,
                vec![
                    string_option("when", "90s"),
                    string_option("message", "Slash reminder"),
                    json!({"type": 5, "name": "mention", "value": true}),
                ],
            ),
        )
        .await;
    let after_creation = Timestamp::now();
    handler
        .message(
            ctx.clone(),
            discord_message("602", "!remindme 0 Invalid reminder"),
        )
        .await;
    let rule = CommandPolicyRule::new_user_rule(
        "100".to_owned(),
        ACTOR.to_owned(),
        PolicyResource::Command {
            module_id: "scheduler".to_owned(),
            command_name: "remind".to_owned(),
        },
        PolicyEffect::Deny,
        0,
        ACTOR.to_owned(),
    )
    .unwrap();
    state.storage.upsert_policy_rule(rule, None).await.unwrap();
    handler
        .message(
            ctx.clone(),
            discord_message("603", "!remindme 90 Denied reminder"),
        )
        .await;
    handler
        .interaction_create(
            ctx,
            discord_slash(
                "604",
                "remind",
                None,
                vec![
                    string_option("when", "90s"),
                    string_option("message", "Denied slash reminder"),
                ],
            ),
        )
        .await;

    let jobs = state
        .scheduler
        .list_jobs("100", ACTOR, false, 10)
        .await
        .unwrap();
    assert_eq!(jobs.len(), 2, "{jobs:?}");
    let mut messages: Vec<_> = jobs.iter().map(|job| job.content.as_str()).collect();
    messages.sort_unstable();
    assert_eq!(messages, ["Prefix reminder", "Slash reminder"]);
    let delay = SignedDuration::from_secs(90);
    for job in &jobs {
        assert_eq!(job.module_id, "scheduler");
        assert_eq!(job.guild_id, "100");
        assert_eq!(job.channel_id, "101");
        assert_eq!(job.creator_user_id, ACTOR);
        assert!(job.mention_creator);
        assert!(job.is_pending(), "{job:?}");
        assert!(
            job.run_at.duration_since(before_creation) >= delay,
            "{job:?}"
        );
        assert!(
            job.run_at.duration_since(after_creation) <= delay,
            "{job:?}"
        );
    }
    shard_manager.shutdown_all().await;
}
