use sqlx::{Postgres, migrate::MigrateDatabase, postgres::PgConnectOptions};

use crate::policy::{CommandPolicyEngine, PolicyEffect, PolicyResource};

use super::{CommandPolicyRule, Storage, Uuid};

const USER: &str = "42";

fn guild_id() -> String {
    (Uuid::new_v4().as_u128() as u64).max(1).to_string()
}

fn user_rule(guild: &str) -> CommandPolicyRule {
    CommandPolicyRule::new_user_rule(
        guild.to_owned(),
        USER.into(),
        PolicyResource::Command {
            module_id: "progression".into(),
            command_name: "bank".into(),
        },
        PolicyEffect::Deny,
        0,
        "43".into(),
    )
    .unwrap()
}

// Use the runtime's revision-first refresh sequence without local invalidation.
async fn refresh_rules(
    reader: &Storage,
    cache: &CommandPolicyEngine,
    guild: &str,
) -> Vec<CommandPolicyRule> {
    let revision = reader.get_policy_revision(guild).await.unwrap();
    if let Some((cached_revision, rules)) = cache.get_cached_rules(guild)
        && cached_revision >= revision
    {
        return rules;
    }
    let rules = reader.list_policy_rules(guild).await.unwrap();
    cache.set_cached_rules(guild, revision, rules.clone());
    rules
}

async fn assert_policy_revision_contract(writer: Storage, reader: Storage) {
    let guild = &guild_id();
    let other = &guild_id();
    let fresh = &guild_id();
    let cache = CommandPolicyEngine::new();
    assert!(refresh_rules(&reader, &cache, guild).await.is_empty());
    assert_eq!(reader.get_policy_revision(guild).await.unwrap(), 1);
    assert!(
        !writer
            .delete_policy_rule(fresh, Uuid::new_v4(), None)
            .await
            .unwrap()
    );
    assert_eq!(reader.get_policy_revision(fresh).await.unwrap(), 1);
    assert_eq!(writer.reset_policy_rules(fresh, None).await.unwrap(), 0);
    assert_eq!(reader.get_policy_revision(fresh).await.unwrap(), 2);

    let mut rule = user_rule(guild);
    let other_rule = user_rule(other);
    writer.upsert_policy_rule(rule.clone(), None).await.unwrap();
    assert_eq!(reader.get_policy_revision(guild).await.unwrap(), 2);
    assert_eq!(refresh_rules(&reader, &cache, guild).await[0].id, rule.id);
    writer
        .upsert_policy_rule(other_rule.clone(), None)
        .await
        .unwrap();

    rule.priority = 12;
    let updated = writer.upsert_policy_rule(rule.clone(), None).await.unwrap();
    assert_eq!(updated.version, rule.version + 1);
    assert_eq!(reader.get_policy_revision(guild).await.unwrap(), 3);
    assert_eq!(refresh_rules(&reader, &cache, guild).await[0].priority, 12);

    assert!(
        !writer
            .delete_policy_rule(guild, other_rule.id, None)
            .await
            .unwrap()
    );
    assert!(
        writer
            .replace_policy_rules(guild, Some(2), vec![], None)
            .await
            .unwrap_err()
            .to_string()
            .contains("Revision conflict")
    );
    let replacement = user_rule(guild);
    let mut foreign_id = replacement.clone();
    foreign_id.id = other_rule.id;
    assert!(
        writer
            .replace_policy_rules(guild, Some(3), vec![replacement.clone(), foreign_id], None)
            .await
            .is_err()
    );
    assert!(
        writer
            .replace_policy_rules(guild, Some(3), vec![replacement.clone(); 2], None)
            .await
            .is_err()
    );
    assert_eq!(reader.get_policy_revision(guild).await.unwrap(), 3);
    assert_eq!(
        reader.list_policy_rules(guild).await.unwrap()[0].id,
        rule.id
    );

    writer
        .replace_policy_rules(guild, Some(3), vec![replacement.clone()], None)
        .await
        .unwrap();
    assert_eq!(reader.get_policy_revision(guild).await.unwrap(), 4);
    assert_eq!(
        refresh_rules(&reader, &cache, guild).await[0].id,
        replacement.id
    );
    assert!(
        writer
            .delete_policy_rule(guild, replacement.id, None)
            .await
            .unwrap()
    );
    assert_eq!(reader.get_policy_revision(guild).await.unwrap(), 5);
    assert!(refresh_rules(&reader, &cache, guild).await.is_empty());

    writer.upsert_policy_rule(rule, None).await.unwrap();
    assert_eq!(refresh_rules(&reader, &cache, guild).await.len(), 1);
    writer.erase_guild_user_data(guild, USER).await.unwrap();
    assert_eq!(reader.get_policy_revision(guild).await.unwrap(), 7);
    assert!(refresh_rules(&reader, &cache, guild).await.is_empty());
    writer.erase_guild_user_data(guild, USER).await.unwrap();
    assert_eq!(reader.get_policy_revision(guild).await.unwrap(), 7);
    assert_eq!(writer.bump_policy_revision(guild).await.unwrap(), 8);
    assert_eq!(reader.get_policy_revision(guild).await.unwrap(), 8);
    assert_eq!(reader.get_policy_revision(other).await.unwrap(), 2);
    assert_eq!(
        reader.list_policy_rules(other).await.unwrap()[0].id,
        other_rule.id
    );
}

#[tokio::test]
async fn memory_policy_revisions_and_refresh() {
    let writer = Storage::connect(None).await.unwrap();
    assert_policy_revision_contract(writer.clone(), writer).await;
}

#[tokio::test]
async fn postgres_policy_revisions_and_refresh() {
    let Some(database_url) = std::env::var("DATABASE_URL")
        .ok()
        .filter(|url| !url.trim().is_empty())
    else {
        eprintln!("SKIPPING PostgreSQL policy revision test: DATABASE_URL not set");
        return;
    };
    let options = database_url.parse::<PgConnectOptions>().unwrap();
    assert!(
        options.get_socket().is_none()
            && matches!(
                options.get_host(),
                "127.0.0.1" | "localhost" | "[::1]" | "::1"
            ),
        "policy revision tests require a loopback PostgreSQL instance"
    );
    let mut url = url::Url::parse(&database_url).unwrap();
    let database = format!("policy_revisions_{}", Uuid::new_v4().simple());
    url.set_path(&format!("/{database}"));
    // SQLx applies dbname query options after the URL path.
    url.query_pairs_mut().append_pair("dbname", &database);
    Postgres::create_database(url.as_str()).await.unwrap();
    let fixture_url = url.to_string();
    let result = tokio::spawn(async move {
        let writer = Storage::connect(Some(&fixture_url)).await.unwrap();
        let reader = Storage::connect(Some(&fixture_url)).await.unwrap();
        assert_policy_revision_contract(writer.clone(), reader.clone()).await;
        assert_existing_policy_revisions_and_concurrent_replace(writer, reader).await;
    })
    .await;
    let cleanup = Postgres::force_drop_database(url.as_str()).await;
    result.unwrap();
    cleanup.unwrap();
}

async fn assert_existing_policy_revisions_and_concurrent_replace(
    writer: Storage,
    other_writer: Storage,
) {
    let Storage::Postgres(postgres) = &writer else {
        panic!("expected PostgreSQL");
    };
    let guild = &guild_id();
    let mut invalid = user_rule(guild);
    invalid.effect = "invalid".into();
    assert!(writer.upsert_policy_rule(invalid, None).await.is_err());
    assert_eq!(other_writer.get_policy_revision(guild).await.unwrap(), 1);
    assert!(
        other_writer
            .list_policy_rules(guild)
            .await
            .unwrap()
            .is_empty()
    );

    let existing = writer
        .upsert_policy_rule(user_rule(guild), None)
        .await
        .unwrap();
    // Older versions could leave existing rules at revision 1.
    sqlx::query("UPDATE command_policy_revisions SET revision = 1 WHERE guild_id = $1")
        .bind(guild)
        .execute(postgres.pool())
        .await
        .unwrap();
    assert_eq!(other_writer.get_policy_revision(guild).await.unwrap(), 1);
    let listed = other_writer.list_policy_rules(guild).await.unwrap();
    assert_eq!(listed[0].id, existing.id);
    assert_eq!(listed[0].created_at, existing.created_at);

    let added = user_rule(guild);
    let mut updated = existing.clone();
    updated.priority = 12;
    let (replace, upsert) = tokio::join!(
        writer.replace_policy_rules(guild, Some(1), vec![existing.clone(), added.clone()], None),
        other_writer.upsert_policy_rule(updated, None),
    );
    upsert.unwrap();
    let expected_revision = match replace {
        Ok(_) => 3,
        Err(error) => {
            assert!(error.to_string().contains("Revision conflict"), "{error}");
            2
        }
    };
    assert_eq!(
        other_writer.get_policy_revision(guild).await.unwrap(),
        expected_revision
    );
    let rules = other_writer.list_policy_rules(guild).await.unwrap();
    assert_eq!(rules.len(), if expected_revision == 3 { 2 } else { 1 });
    assert_eq!(rules[0].id, existing.id);
    assert_eq!(rules[0].created_at, existing.created_at);
    assert_eq!(rules[0].priority, 12);

    // A legacy rule without a revision row still starts at the implicit baseline.
    let added = writer.upsert_policy_rule(added, None).await.unwrap();
    sqlx::query("DELETE FROM command_policy_revisions WHERE guild_id = $1")
        .bind(guild)
        .execute(postgres.pool())
        .await
        .unwrap();
    assert_eq!(other_writer.get_policy_revision(guild).await.unwrap(), 1);
    assert!(
        writer
            .delete_policy_rule(guild, added.id, None)
            .await
            .unwrap()
    );
    assert_eq!(other_writer.get_policy_revision(guild).await.unwrap(), 2);
    assert_eq!(
        other_writer.list_policy_rules(guild).await.unwrap()[0].id,
        existing.id
    );
}
