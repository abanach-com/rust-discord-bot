use std::{path::Path, str::FromStr};

use serde_json::{Value, json};
use serenity::all::EventHandler;
use sqlx::{PgPool, postgres::PgConnectOptions};

use crate::{
    AppState,
    discord::{
        Handler,
        test_gateway::{self, APP_OWNER, GUILD, GUILD_OWNER, Gateway, OTHER_GUILD},
    },
    policy::{CommandPolicyRule, PolicyEffect, PolicyResource},
    storage::{Storage, UpdateModuleSettingsParams},
};

async fn state(database_url: Option<String>) -> AppState {
    let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts");
    test_gateway::bootstrap(&scripts, database_url).await
}

async fn enable(state: &AppState, guild: &str) {
    super::set_enabled(&state.storage, guild, GUILD_OWNER, true)
        .await
        .unwrap();
    state
        .storage
        .update_module_settings_with_audit(UpdateModuleSettingsParams {
            guild_id: guild,
            module_id: "progression",
            enabled: true,
            config: json!({}),
            actor_id: Some(GUILD_OWNER),
            audit_event: "synthetic_setup",
            audit_data: json!({}),
        })
        .await
        .unwrap();
}

async fn deny_bank(state: &AppState, guild: &str) {
    let rule = CommandPolicyRule::new_guild_rule(
        guild.into(),
        PolicyResource::Command {
            module_id: "progression".into(),
            command_name: "bank".into(),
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
}

async fn prefix(gateway: &Gateway, handler: &Handler, id: &str, guild: &str, content: &str) {
    test_gateway::dispatch(handler, &gateway.ctx, id, APP_OWNER, guild, content).await;
}

async fn slash_bank(
    gateway: &Gateway,
    handler: &Handler,
    id: &str,
    guild: &str,
    branch: &str,
    amount: Option<i64>,
) {
    let options = amount
        .map(|amount| json!({"type": 4, "name": "amount", "value": amount}))
        .into_iter()
        .collect();
    handler
        .interaction_create(
            gateway.ctx.clone(),
            test_gateway::interaction(id, guild, "bank", Some(branch), options),
        )
        .await;
}

fn assert_reply(reply: &Value, text: &str, ephemeral: bool) {
    let content = reply["content"].as_str().unwrap();
    assert!(content.contains(text), "{reply}");
    for field in ["parse", "roles", "users"] {
        assert_eq!(reply["allowed_mentions"][field], json!([]), "{reply}");
    }
    assert_eq!(
        reply["flags"].as_u64().unwrap_or_default() & 64 != 0,
        ephemeral,
        "{reply}"
    );
}

async fn assert_last_replies(gateway: &Gateway, prefix_text: &str, slash_text: &str) {
    let dm = gateway.discord.direct_messages.lock().await;
    let slash = gateway.discord.interaction_messages.lock().await;
    assert_reply(dm.last().unwrap(), prefix_text, false);
    assert_reply(slash.last().unwrap(), slash_text, true);
}

async fn wallet_and_bank(storage: &Storage, guild: &str) -> (i64, i64) {
    let wallet = storage
        .get_member_progress(guild, APP_OWNER)
        .await
        .unwrap()
        .coins;
    let export = storage
        .export_noctis_user_data(guild, APP_OWNER)
        .await
        .unwrap();
    let bank = export["economy_bank_balances"]
        .first()
        .map_or(0, |row| row["balance"].as_i64().unwrap());
    assert_eq!(
        storage.wallet_and_bank(guild, APP_OWNER).await.unwrap(),
        (wallet, bank)
    );
    (wallet, bank)
}

async fn ledger(storage: &Storage, guild: &str) -> Vec<Value> {
    let mut export = storage
        .export_noctis_user_data(guild, APP_OWNER)
        .await
        .unwrap();
    let mut ledger = export.remove("economy_ledger").unwrap();
    ledger.reverse();
    ledger
}

async fn seed_projected_wallet(pool: &PgPool, guild: &str, wallet: i64, bank: i64) {
    // Seed the fields populated by the importer and a pre-existing ledger row.
    sqlx::query("INSERT INTO member_progress (guild_id, user_id, coins) VALUES ($1, $2, $3)")
        .bind(guild)
        .bind(APP_OWNER)
        .bind(wallet)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO economy_bank_balances (guild_id, user_id, balance) VALUES ($1, $2, $3)",
    )
    .bind(guild)
    .bind(APP_OWNER)
    .bind(bank)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO economy_ledger (guild_id, user_id, legacy_id, wallet_delta, bank_delta, kind)
         VALUES ($1, $2, 420, -3, 3, 'deposit')",
    )
    .bind(guild)
    .bind(APP_OWNER)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
#[ignore = "requires disposable loopback PostgreSQL and NOCTIS_COMMUNITY_ENABLED=true"]
async fn postgres_wallet_aliases_book_once_under_the_same_policy_as_slash() {
    let url =
        std::env::var("M02_WALLET_TEST_DATABASE_URL").expect("set the M-02 wallet fixture URL");
    let options = PgConnectOptions::from_str(&url).unwrap();
    assert_eq!(options.get_host(), "127.0.0.1");
    assert!(options.get_socket().is_none());
    assert_eq!(options.get_database(), Some("m02_wallet_fixture"));
    for guild in [GUILD, OTHER_GUILD] {
        assert!(crate::storage::community_progression::enabled_for_guild(
            guild
        ));
    }
    let state = state(Some(url)).await;
    let Storage::Postgres(store) = &state.storage else {
        panic!("expected PostgreSQL");
    };
    let pool = store.pool();
    seed_projected_wallet(pool, GUILD, 150, 20).await;
    seed_projected_wallet(pool, OTHER_GUILD, 90, 40).await;
    assert_bank_entries(&state).await;
}

async fn assert_bank_entries(state: &AppState) {
    let storage = &state.storage;
    storage
        .adjust_member_progress(GUILD, GUILD_OWNER, 0, 77, 0)
        .await
        .unwrap();
    let history = [
        ledger(storage, GUILD).await,
        ledger(storage, OTHER_GUILD).await,
    ];
    assert!(history.iter().all(|rows| rows.len() == 1));
    let gateway = Gateway::start().await;
    let handler = Handler::new(state.clone());

    prefix(&gateway, &handler, "500", GUILD, "!deposit 10").await;
    assert!(gateway.discord.direct_messages.lock().await.is_empty());
    assert_eq!(wallet_and_bank(storage, GUILD).await, (150, 20));
    enable(state, GUILD).await;
    enable(state, OTHER_GUILD).await;

    tokio::join!(
        prefix(&gateway, &handler, "501", GUILD, "!deposit 30"),
        prefix(&gateway, &handler, "501", GUILD, "!deposit 30"),
    );
    assert_eq!(wallet_and_bank(storage, GUILD).await, (120, 50));
    assert_eq!(wallet_and_bank(storage, OTHER_GUILD).await, (90, 40));
    assert_eq!(gateway.discord.direct_messages.lock().await.len(), 1);
    tokio::join!(
        slash_bank(&gateway, &handler, "601", GUILD, "withdraw", Some(5)),
        slash_bank(&gateway, &handler, "601", GUILD, "withdraw", Some(5)),
    );
    assert_eq!(wallet_and_bank(storage, GUILD).await, (125, 45));
    {
        let dm = gateway.discord.direct_messages.lock().await;
        assert_reply(dm.last().unwrap(), "Moved **30**", false);
        let replies = gateway.discord.interaction_messages.lock().await;
        let confirmations: Vec<_> = replies
            .iter()
            .filter(|reply| {
                reply["content"]
                    .as_str()
                    .is_some_and(|text| text.contains("Moved **5**"))
            })
            .collect();
        assert_eq!(confirmations.len(), 1);
        assert_reply(confirmations[0], "Moved **5**", true);
    }
    handler
        .interaction_create(
            gateway.ctx.clone(),
            test_gateway::interaction("609", GUILD, "balance", None, vec![]),
        )
        .await;
    assert!(
        gateway
            .discord
            .interaction_messages
            .lock()
            .await
            .last()
            .unwrap()["content"]
            .as_str()
            .unwrap()
            .contains("Wallet **125** coins, bank **45**.")
    );

    prefix(&gateway, &handler, "502", OTHER_GUILD, "!withdraw ALL").await;
    assert_eq!(wallet_and_bank(storage, OTHER_GUILD).await, (130, 0));
    slash_bank(&gateway, &handler, "602", OTHER_GUILD, "deposit", None).await;
    assert_eq!(wallet_and_bank(storage, OTHER_GUILD).await, (0, 130));
    assert_last_replies(&gateway, "Moved **40**", "Moved **130**").await;
    prefix(&gateway, &handler, "503", GUILD, "!deposit 30").await;
    assert_eq!(wallet_and_bank(storage, GUILD).await, (95, 75));

    // A wallet-only account can use "all" even above the maximum explicit amount.
    let large_wallet = 1_000_000_000_001;
    storage
        .adjust_member_progress(GUILD, GUILD_OWNER, 0, large_wallet - 77, 0)
        .await
        .unwrap();
    test_gateway::dispatch(
        &handler,
        &gateway.ctx,
        "516",
        GUILD_OWNER,
        GUILD,
        "!deposit all",
    )
    .await;
    assert_eq!(
        storage.wallet_and_bank(GUILD, GUILD_OWNER).await.unwrap(),
        (0, large_wallet)
    );
    let other_user_data = storage
        .export_noctis_user_data(GUILD, GUILD_OWNER)
        .await
        .unwrap();

    for (id, command) in [
        ("504", "!deposit"),
        ("505", "!deposit 0"),
        ("506", "!withdraw -1"),
        ("507", "!deposit 1.5"),
        ("508", "!withdraw 1000000000001"),
        ("509", "!deposit all 1"),
    ] {
        prefix(&gateway, &handler, id, GUILD, command).await;
        let dm = gateway.discord.direct_messages.lock().await;
        assert_reply(dm.last().unwrap(), "Invalid command arguments", false);
    }
    for (id, amount) in [("603", 0), ("604", -1), ("605", 1_000_000_000_001)] {
        slash_bank(&gateway, &handler, id, GUILD, "deposit", Some(amount)).await;
        let replies = gateway.discord.interaction_messages.lock().await;
        assert_reply(
            replies.last().unwrap(),
            "error occurred while processing",
            true,
        );
    }
    prefix(&gateway, &handler, "510", GUILD, "!withdraw 900").await;
    slash_bank(&gateway, &handler, "606", GUILD, "deposit", Some(900)).await;
    assert_last_replies(&gateway, "Insufficient funds", "Insufficient funds").await;

    deny_bank(state, GUILD).await;
    // The dashboard invalidates the process cache after saving the policy.
    state.policy_engine.invalidate(GUILD);
    prefix(&gateway, &handler, "511", GUILD, "!withdraw all").await;
    slash_bank(&gateway, &handler, "607", GUILD, "withdraw", None).await;
    assert_last_replies(&gateway, "Denied by policy rule", "Denied by policy rule").await;
    prefix(&gateway, &handler, "513", GUILD, "!deposit 1").await;
    assert_last_replies(&gateway, "Denied by policy rule", "Denied by policy rule").await;
    prefix(&gateway, &handler, "512", OTHER_GUILD, "!withdraw 10").await;

    assert_eq!(wallet_and_bank(storage, GUILD).await, (95, 75));
    assert_eq!(wallet_and_bank(storage, OTHER_GUILD).await, (10, 120));
    for ((guild, expected), previous) in [
        (
            GUILD,
            [
                (-30, 30, "deposit"),
                (5, -5, "withdraw"),
                (-30, 30, "deposit"),
            ],
        ),
        (
            OTHER_GUILD,
            [
                (40, -40, "withdraw"),
                (-130, 130, "deposit"),
                (10, -10, "withdraw"),
            ],
        ),
    ]
    .into_iter()
    .zip(&history)
    {
        let rows = ledger(storage, guild).await;
        assert_eq!(&rows[..previous.len()], previous);
        let booked: Vec<_> = rows[previous.len()..]
            .iter()
            .map(|row| {
                assert!(row["legacy_id"].as_i64().unwrap() < 0);
                assert!(row["counterparty_user_id"].is_null());
                assert!(row["created_at"].is_string());
                (
                    row["wallet_delta"].as_i64().unwrap(),
                    row["bank_delta"].as_i64().unwrap(),
                    row["kind"].as_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(booked, expected);
    }
    assert_eq!(other_user_data["economy_ledger"].len(), 1);
    assert_eq!(
        other_user_data["economy_ledger"][0]["bank_delta"],
        large_wallet
    );

    // Distinct concurrent withdrawals may only spend the available bank balance once.
    tokio::join!(
        prefix(&gateway, &handler, "514", OTHER_GUILD, "!withdraw 100"),
        slash_bank(
            &gateway,
            &handler,
            "608",
            OTHER_GUILD,
            "withdraw",
            Some(100)
        ),
    );
    assert_eq!(wallet_and_bank(storage, OTHER_GUILD).await, (110, 20));
    assert_eq!(ledger(storage, OTHER_GUILD).await.len(), 5);
    // Filling the wallet before withdrawing must roll back an overflow on either entry.
    storage
        .adjust_member_progress(OTHER_GUILD, APP_OWNER, 0, i64::MAX - 110, 0)
        .await
        .unwrap();
    let booked = ledger(storage, OTHER_GUILD).await;
    prefix(&gateway, &handler, "515", OTHER_GUILD, "!withdraw 1").await;
    slash_bank(&gateway, &handler, "610", OTHER_GUILD, "withdraw", Some(1)).await;
    assert_eq!(wallet_and_bank(storage, OTHER_GUILD).await, (i64::MAX, 20));
    assert_eq!(ledger(storage, OTHER_GUILD).await, booked);

    let erasure = storage
        .erase_guild_user_data(GUILD, APP_OWNER)
        .await
        .unwrap();
    assert!(erasure.progression_erased);
    let export = storage
        .export_noctis_user_data(GUILD, APP_OWNER)
        .await
        .unwrap();
    for key in ["economy_bank_balances", "economy_ledger"] {
        assert!(export[key].is_empty());
    }
    assert_eq!(
        storage.wallet_and_bank(GUILD, APP_OWNER).await.unwrap(),
        (0, 0)
    );
    assert_eq!(
        storage
            .export_noctis_user_data(GUILD, GUILD_OWNER)
            .await
            .unwrap(),
        other_user_data
    );
    assert_eq!(wallet_and_bank(storage, OTHER_GUILD).await, (i64::MAX, 20));
    assert_eq!(ledger(storage, OTHER_GUILD).await, booked);
    gateway.stop().await;
}

#[tokio::test]
async fn memory_wallet_aliases_match_slash_and_respect_community_scope() {
    // Exercise the real environment gates without modifying process-wide variables
    // while other tests are running.
    let Ok(scenario) = std::env::var("M02_MEMORY_BANK_SCENARIO") else {
        for scenario in ["enabled", "disabled", "development_scope"] {
            let mut child = tokio::process::Command::new(std::env::current_exe().unwrap());
            child.args([
                "--exact",
                concat!(
                    "discord::prefix::bank_tests::",
                    "memory_wallet_aliases_match_slash_and_respect_community_scope"
                ),
            ]);
            child
                .env("M02_MEMORY_BANK_SCENARIO", scenario)
                .env(
                    "NOCTIS_COMMUNITY_ENABLED",
                    if scenario == "disabled" {
                        "false"
                    } else {
                        "true"
                    },
                )
                .env_remove("DISCORD_DEV_GUILD_ID");
            if scenario == "development_scope" {
                child.env("DISCORD_DEV_GUILD_ID", GUILD);
            }
            let output = child.output().await.unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success() && stdout.contains("1 passed;"),
                "{scenario}: {stdout} {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        return;
    };

    let state = state(None).await;
    if scenario == "enabled" {
        for (guild, wallet, bank) in [(GUILD, 150, 20), (OTHER_GUILD, 90, 40)] {
            state
                .storage
                .adjust_member_progress(guild, APP_OWNER, 0, wallet + bank, 0)
                .await
                .unwrap();
            state
                .storage
                .move_bank(guild, APP_OWNER, true, Some(bank))
                .await
                .unwrap();
        }
        assert_bank_entries(&state).await;
        return;
    }

    let gateway = Gateway::start().await;
    let handler = Handler::new(state.clone());
    let guild = if scenario == "disabled" {
        GUILD
    } else {
        OTHER_GUILD
    };
    enable(&state, guild).await;
    state
        .storage
        .adjust_member_progress(guild, APP_OWNER, 0, 25, 0)
        .await
        .unwrap();
    prefix(&gateway, &handler, "810", guild, "!deposit 10").await;
    slash_bank(&gateway, &handler, "811", guild, "deposit", Some(10)).await;
    assert_last_replies(
        &gateway,
        "Bank storage is unavailable",
        "Bank storage is unavailable",
    )
    .await;
    assert_eq!(wallet_and_bank(&state.storage, guild).await, (25, 0));
    assert!(ledger(&state.storage, guild).await.is_empty());
    if scenario == "development_scope" {
        enable(&state, GUILD).await;
        state
            .storage
            .adjust_member_progress(GUILD, APP_OWNER, 0, 25, 0)
            .await
            .unwrap();
        prefix(&gateway, &handler, "812", GUILD, "!deposit all").await;
        assert_eq!(wallet_and_bank(&state.storage, GUILD).await, (0, 25));
    }
    gateway.stop().await;
}

#[tokio::test]
async fn reptop_uses_the_guild_reputation_ranking_and_private_delivery() {
    let state = state(None).await;
    let gateway = Gateway::start().await;
    let handler = Handler::new(state.clone());
    for (guild, user, points) in [
        (GUILD, APP_OWNER, 7),
        (GUILD, GUILD_OWNER, 11),
        (OTHER_GUILD, APP_OWNER, 277),
    ] {
        state
            .storage
            .adjust_member_progress(guild, user, 0, 0, points)
            .await
            .unwrap();
    }
    for (index, guild) in [GUILD, OTHER_GUILD].into_iter().enumerate() {
        enable(&state, guild).await;
        prefix(
            &gateway,
            &handler,
            &(850 + index).to_string(),
            guild,
            "!reptop",
        )
        .await;
        handler
            .interaction_create(
                gateway.ctx.clone(),
                test_gateway::interaction(
                    &(860 + index).to_string(),
                    guild,
                    "leaderboard",
                    None,
                    vec![json!({"type": 3, "name": "metric", "value": "reputation"})],
                ),
            )
            .await;
        let dm = gateway.discord.direct_messages.lock().await;
        let replies = gateway.discord.interaction_messages.lock().await;
        let prefix_reply = dm.last().unwrap();
        let slash_reply = replies.last().unwrap();
        assert_reply(prefix_reply, "Leaderboard by", false);
        assert_reply(slash_reply, "Leaderboard by", true);
        assert_eq!(prefix_reply["content"], slash_reply["content"]);
        let content = prefix_reply["content"].as_str().unwrap();
        if guild == GUILD {
            assert!(content.find("**11**").unwrap() < content.find("**7**").unwrap());
            assert!(!content.contains("**277**"));
        } else {
            assert!(content.contains("**277**") && !content.contains("**11**"));
        }
    }
    gateway.stop().await;
}
