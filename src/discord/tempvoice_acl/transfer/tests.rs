use super::*;

#[test]
fn companion_revokes_owner_grant_but_preserves_unrelated_overwrites() {
    let former = UserId::new(101);
    let next = UserId::new(102);
    let other = PermissionOverwrite {
        kind: PermissionOverwriteType::Member(UserId::new(103)),
        allow: Permissions::ATTACH_FILES,
        deny: Permissions::ADD_REACTIONS,
    };
    let owner = PermissionOverwrite {
        kind: PermissionOverwriteType::Member(former),
        allow: Permissions::VIEW_CHANNEL
            | Permissions::SEND_MESSAGES
            | Permissions::READ_MESSAGE_HISTORY,
        deny: Permissions::empty(),
    };
    let overwrites = [owner, other.clone()];
    let result = companion_overwrites(&overwrites, former, next, &[]);
    assert_eq!(result.len(), 2);
    assert!(result.contains(&other));
    assert!(
        result
            .iter()
            .any(|entry| entry.kind == PermissionOverwriteType::Member(next)
                && entry.allow.contains(Permissions::SEND_MESSAGES))
    );
    assert!(
        result
            .iter()
            .all(|entry| entry.kind != PermissionOverwriteType::Member(former))
    );
    let blocked = companion_overwrites(&overwrites, former, next, &[(former, "blocked".into())]);
    assert!(blocked.iter().any(
        |entry| entry.kind == PermissionOverwriteType::Member(former)
            && entry.deny.contains(Permissions::VIEW_CHANNEL)
    ));
}

#[test]
fn voice_reconciliation_removes_native_owner_controls_and_inherits_access() {
    let former = UserId::new(101);
    let next = UserId::new(102);
    let mut voice = GuildChannel::default();
    voice.guild_id = GuildId::new(109);
    let baseline = voice.clone();
    voice.permission_overwrites.push(PermissionOverwrite {
        kind: PermissionOverwriteType::Member(former),
        allow: super::super::super::tempvoice::owner_permissions(true)
            | Permissions::PRIORITY_SPEAKER,
        deny: Permissions::empty(),
    });
    let acl = Room {
        owner: next.to_string(),
        creator: "108".into(),
        category: None,
        mode: "locked".into(),
        waiting: false,
        waiting_channel: None,
        native_admin: true,
        owner_can_transfer: None,
    };
    let users = [(former, "trusted".to_owned())];
    let result = super::super::desired_overwrites(
        &voice,
        &baseline,
        &acl,
        &users,
        UserId::new(107),
        Some(former),
    )
    .unwrap();
    let previous = result
        .iter()
        .find(|row| row.kind == PermissionOverwriteType::Member(former))
        .unwrap();
    assert!(
        previous
            .allow
            .contains(Permissions::CONNECT | Permissions::PRIORITY_SPEAKER)
    );
    assert!(!previous.allow.contains(Permissions::MANAGE_CHANNELS));
    let current = result
        .iter()
        .find(|row| row.kind == PermissionOverwriteType::Member(next))
        .unwrap();
    assert!(
        current
            .allow
            .contains(Permissions::MANAGE_CHANNELS | Permissions::CONNECT)
    );
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL fixture populated by the synthetic importer"]
async fn m05_monitor_transfer_keeps_the_imported_profile_acl_and_two_guilds_isolated() {
    let pool = crate::arpg::monitor_fixture().await;
    let (guild, owner): (String, String) = sqlx::query_as(
        "SELECT guild_id, owner_user_id FROM temp_voice_channels WHERE channel_id = '2113'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(owner, "2109");
    let other = if guild == "1102" { "1101" } else { "1102" };
    sqlx::raw_sql(
        "INSERT INTO temp_voice_creators (guild_id, channel_id) VALUES ('1102', '2901'), ('1101', '2901');",
    ).execute(&pool).await.unwrap();
    sqlx::query(
        "INSERT INTO temp_voice_channels (guild_id, channel_id, creator_channel_id, owner_user_id, name)
         VALUES ($1,'2113','2901','2109','Other tenant')",
    ).bind(other).execute(&pool).await.unwrap();
    sqlx::query(
        "INSERT INTO temp_voice_user_profiles (guild_id,user_id,name,status,legacy_creator_channel_id)
         VALUES ($1, '2111', 'Target name', 'Target status', '2108'), ($2, '2111', 'Wrong tenant', NULL, NULL)",
    ).bind(&guild).bind(other).execute(&pool).await.unwrap();
    let profile = super::super::super::tempvoice::load_creator(&pool, &guild, "2108", "2111")
        .await
        .unwrap()
        .unwrap();
    let identity = Identity::new(&profile, "Other display", 1);
    assert_eq!(identity.name, "Target name");
    assert_eq!(identity.status.as_deref(), Some("Target status"));

    let mut tx = pool.begin().await.unwrap();
    assert!(
        stage(&mut tx, &guild, "2113", &owner, "2111", &owner, &identity)
            .await
            .unwrap()
    );
    assert!(
        !stage(&mut tx, &guild, "2113", "2111", "2112", &owner, &identity)
            .await
            .unwrap()
    );
    assert!(
        !stage(&mut tx, &guild, "2113", &owner, "2112", &owner, &identity)
            .await
            .unwrap()
    );
    tx.commit().await.unwrap();

    let restarted = crate::arpg::monitor_fixture().await;
    let mut tx = restarted.begin().await.unwrap();
    let job = pending(&mut tx, &guild, "2113").await.unwrap().unwrap();
    assert_eq!(job.former_owner.get(), 2109);
    assert_eq!(job.owner.get(), 2111);
    assert_eq!(job.name, "Target name");
    assert_eq!(job.status.as_deref(), Some("Target status"));
    assert!(pending(&mut tx, other, "2113").await.unwrap().is_none());
    let other_owner: String = sqlx::query_scalar(
        "SELECT owner_user_id FROM temp_voice_channels WHERE guild_id = $1 AND channel_id = '2113'",
    )
    .bind(other)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(other_owner, "2109");

    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM temp_voice_acl_reconciliation WHERE guild_id = $1 AND channel_id = '2113'",
    ).bind(guild).fetch_one(&mut *tx).await.unwrap();
    assert_eq!(count, 1);
}

mod entry_points;
