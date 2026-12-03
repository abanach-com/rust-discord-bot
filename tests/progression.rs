use std::path::PathBuf;

use rusty_discord_bot::{
    lua::{
        LuaAction, LuaEngine, LuaEventContext, LuaExecutionContext, LuaLimits, ProgressionOperation,
    },
    storage::{
        AdjustMemberProgressParams, CoinTransferOutcome, DailyClaimOutcome, MemoryStore,
        ProgressMetric, ReputationGrantOutcome,
    },
};
use serde_json::json;

fn engine() -> LuaEngine {
    LuaEngine::load(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("scripts"),
        LuaLimits {
            memory_bytes: 4 * 1024 * 1024,
            instruction_limit: 200_000,
            hook_granularity: 100,
        },
    )
    .expect("bundled Lua modules should load")
}

fn command_context(
    permissions: &str,
    options: serde_json::Value,
    config: serde_json::Value,
) -> LuaExecutionContext {
    LuaExecutionContext {
        guild_id: Some("100000000000000001".to_owned()),
        channel_id: "100000000000000002".to_owned(),
        user_id: "100000000000000003".to_owned(),
        user_name: "Tester".to_owned(),
        member_roles: Vec::new(),
        member_permissions: permissions.to_owned(),
        locale: "pl".to_owned(),
        options,
        config,
    }
}

#[test]
fn memory_store_applies_xp_cooldown_but_counts_messages() {
    let store = MemoryStore::default();
    let first = store.award_message_xp("guild", "member", 100, 3_600);
    let second = store.award_message_xp("guild", "member", 100, 3_600);

    assert_eq!(first.awarded, 100);
    assert_eq!(first.profile.level, 1);
    assert!(first.leveled_up());
    assert_eq!(second.awarded, 0);
    assert_eq!(second.profile.xp, 100);
    assert_eq!(second.profile.messages, 2);
}

#[test]
fn memory_store_transfers_coins_atomically() {
    let store = MemoryStore::default();
    store.adjust_member_progress("guild", "sender", 0, 500, 0);

    let completed = store
        .transfer_coins("guild", "sender", "recipient", 200)
        .expect("transfer should succeed");
    match completed {
        CoinTransferOutcome::Completed(transfer) => {
            assert_eq!(transfer.sender.coins, 300);
            assert_eq!(transfer.recipient.coins, 200);
        }
        other => panic!("unexpected transfer result: {other:?}"),
    }

    let rejected = store
        .transfer_coins("guild", "sender", "recipient", 400)
        .expect("insufficient funds is an expected outcome");
    assert!(matches!(
        rejected,
        CoinTransferOutcome::InsufficientFunds { balance: 300 }
    ));
    assert_eq!(store.get_member_progress("guild", "sender").coins, 300);
    assert_eq!(store.get_member_progress("guild", "recipient").coins, 200);

    // When audit writing is injected to fail, transfer must fail and balances remain rolled back!
    store.inject_audit_failure(true);
    let audit_fail = store.transfer_coins("guild", "sender", "recipient", 100);
    assert!(
        audit_fail.is_err(),
        "transfer must fail when audit write fails"
    );
    assert_eq!(
        store.get_member_progress("guild", "sender").coins,
        300,
        "sender balance must be rolled back"
    );
    assert_eq!(
        store.get_member_progress("guild", "recipient").coins,
        200,
        "recipient balance must be rolled back"
    );
    store.inject_audit_failure(false);

    let events = store.list_audit_events("guild", 10);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].event, "coins_transferred");
    assert_eq!(events[0].actor_id.as_deref(), Some("sender"));

    // Test adjust_member_progress_with_audit atomicity and audit injection failure
    store.inject_audit_failure(true);
    let adjust_fail = store.adjust_member_progress_with_audit(AdjustMemberProgressParams {
        guild_id: "guild",
        user_id: "sender",
        xp_delta: 500,
        coins_delta: 250,
        reputation_delta: 5,
        actor_id: Some("admin"),
        reason: Some("bonus"),
    });
    assert!(adjust_fail.is_err(), "adjust must fail when audit fails");
    assert_eq!(
        store.get_member_progress("guild", "sender").coins,
        300,
        "balance must not change when audit write fails"
    );
    assert_eq!(
        store.get_member_progress("guild", "sender").xp,
        0,
        "xp must not change when audit write fails"
    );

    store.inject_audit_failure(false);
    let adjust_success = store.adjust_member_progress_with_audit(AdjustMemberProgressParams {
        guild_id: "guild",
        user_id: "sender",
        xp_delta: 500,
        coins_delta: 250,
        reputation_delta: 5,
        actor_id: Some("admin"),
        reason: Some("bonus"),
    });
    assert!(adjust_success.is_ok());
    let sender_profile = store.get_member_progress("guild", "sender");
    assert_eq!(sender_profile.xp, 500);
    assert_eq!(sender_profile.coins, 550);
    assert_eq!(sender_profile.reputation, 5);

    let updated_events = store.list_audit_events("guild", 10);
    assert_eq!(updated_events.len(), 2);
    assert_eq!(updated_events[0].event, "progress_adjusted");
}

#[test]
fn memory_store_enforces_daily_and_reputation_cooldowns() {
    let store = MemoryStore::default();

    let daily = store.claim_daily("guild", "member", 100, 10, 30);
    assert!(matches!(
        daily,
        DailyClaimOutcome::Claimed {
            reward: 100,
            profile,
            ..
        } if profile.coins == 100 && profile.daily_streak == 1
    ));
    assert!(matches!(
        store.claim_daily("guild", "member", 100, 10, 30),
        DailyClaimOutcome::Cooldown { .. }
    ));

    assert!(matches!(
        store.give_reputation("guild", "giver", "member", 1, 86_400),
        ReputationGrantOutcome::Granted {
            amount: 1,
            profile,
            ..
        } if profile.reputation == 1
    ));
    assert!(matches!(
        store.give_reputation("guild", "giver", "other", 1, 86_400),
        ReputationGrantOutcome::Cooldown { .. }
    ));
}

#[test]
fn memory_store_builds_metric_specific_leaderboards() {
    let store = MemoryStore::default();
    store.adjust_member_progress("guild", "alpha", 300, 10, 1);
    store.adjust_member_progress("guild", "beta", 100, 500, 2);

    let xp = store.progression_leaderboard("guild", ProgressMetric::Xp, 10);
    let coins = store.progression_leaderboard("guild", ProgressMetric::Coins, 10);
    let reputation = store.progression_leaderboard("guild", ProgressMetric::Reputation, 10);

    assert_eq!(xp[0].user_id, "alpha");
    assert_eq!(coins[0].user_id, "beta");
    assert_eq!(reputation[0].user_id, "beta");
}

#[tokio::test]
async fn lua_progression_module_exposes_commands_and_message_xp() {
    let engine = engine();
    assert_eq!(
        engine.module_for_command("daily").await.as_deref(),
        Some("progression")
    );
    assert!(engine.command_definitions().await.len() >= 50);

    let actions = engine
        .execute_command(
            "progression",
            "daily",
            command_context("0", json!({}), json!({})),
        )
        .await
        .expect("daily should produce a typed progression operation");
    assert!(matches!(
        actions.first(),
        Some(LuaAction::Progression {
            operation: ProgressionOperation::Daily {
                base_reward: 100,
                streak_bonus: 10,
                max_streak_bonus: 30,
            },
        })
    ));

    let event = LuaEventContext {
        name: "message_create".to_owned(),
        guild_id: Some("100000000000000001".to_owned()),
        channel_id: Some("100000000000000002".to_owned()),
        actor_id: Some("100000000000000003".to_owned()),
        data: json!({
            "message_id": "100000000000000004",
            "content": "To jest normalna wiadomość użytkownika."
        }),
        config: json!({
            "xp_min": 15,
            "xp_max": 25,
            "xp_cooldown_seconds": 60
        }),
    };
    let actions = engine
        .execute_event("progression", "message_create", event)
        .await
        .expect("message event should produce XP operation");
    assert!(matches!(
        actions.first(),
        Some(LuaAction::Progression {
            operation: ProgressionOperation::AwardMessageXp {
                amount: 15..=25,
                cooldown_seconds: 60,
                ..
            },
        })
    ));
}

#[tokio::test]
async fn lua_progress_admin_requires_manage_guild_permission() {
    let engine = engine();
    let options = json!({
        "user": "100000000000000004",
        "xp": 100,
        "coins": 0,
        "reputation": 0,
        "reason": "test"
    });

    let denied = engine
        .execute_command(
            "progression",
            "progressadmin",
            command_context("0", options.clone(), json!({})),
        )
        .await
        .expect("Lua permission denial should be a normal response");
    assert!(matches!(
        denied.first(),
        Some(LuaAction::Reply {
            ephemeral: true,
            ..
        })
    ));

    let allowed = engine
        .execute_command(
            "progression",
            "progressadmin",
            command_context("32", options, json!({})),
        )
        .await
        .expect("authorized correction should produce a typed operation");
    assert!(matches!(
        allowed.first(),
        Some(LuaAction::Progression {
            operation: ProgressionOperation::Adjust { xp_delta: 100, .. },
        })
    ));
}

#[test]
fn memory_store_records_and_checks_role_rewards_idempotently() {
    let store = MemoryStore::default();
    let guild = "guild_1";
    let user = "user_1";
    let role = "role_100";

    // Initially not granted
    assert!(!store.is_role_reward_granted(guild, user, role));

    // When Discord API fails, record_role_reward_granted is NOT called, so is_role_reward_granted remains false
    assert!(!store.is_role_reward_granted(guild, user, role));

    // When Discord API succeeds, role reward is recorded
    store.record_role_reward_granted(guild, user, role, 5);
    assert!(store.is_role_reward_granted(guild, user, role));

    // Different users, roles, and guilds are isolated
    assert!(!store.is_role_reward_granted(guild, "user_2", role));
    assert!(!store.is_role_reward_granted(guild, user, "role_200"));
    assert!(!store.is_role_reward_granted("guild_2", user, role));

    // Calling record_role_reward_granted again is idempotent
    store.record_role_reward_granted(guild, user, role, 5);
    assert!(store.is_role_reward_granted(guild, user, role));
}

#[tokio::test]
async fn bundled_bank_and_reputation_routes_emit_typed_progression_actions() {
    let engine = engine();
    for (name, options, expected) in [
        (
            "bank",
            json!({"deposit": {"amount": 25}}),
            json!({"type": "bank_move", "deposit": true, "amount": 25}),
        ),
        (
            "bank",
            json!({"withdraw": {}}),
            json!({"type": "bank_move", "deposit": false, "amount": null}),
        ),
        (
            "rep",
            json!({"user": "42", "reason": "Synthetic help"}),
            json!({
                "type": "give_reputation", "user_id": "42", "reason": "Synthetic help",
                "amount": 1, "cooldown_seconds": 86400
            }),
        ),
        (
            "rephistory",
            json!({}),
            json!({"type": "reputation_history"}),
        ),
    ] {
        assert_eq!(
            engine.module_for_command(name).await.as_deref(),
            Some("progression")
        );
        let actions = engine
            .execute_command(
                "progression",
                name,
                command_context("0", options, json!({})),
            )
            .await
            .unwrap();
        let [LuaAction::Progression { operation }] = actions.as_slice() else {
            panic!("expected a progression operation for {name}");
        };
        assert_eq!(serde_json::to_value(operation).unwrap(), expected);
    }
}
