use serde::Serialize;

use crate::storage::RetainedRecordNotice;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PrivacyAction {
    Delete,
    Pseudonymize,
    Retain { days: u32, reason: &'static str },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PrivacyDataset {
    pub key: &'static str,
    pub display_name: &'static str,
    pub owner_module: &'static str,
    pub storage_table: &'static str,
    pub subject_fields: &'static [&'static str],
    pub action: PrivacyAction,
    pub is_exportable: bool,
    /// Dot-separated field path in the privacy export response.
    pub export_key: Option<&'static str>,
    pub description: &'static str,
    #[serde(skip)]
    pub(crate) noctis: Option<NoctisPrivacy>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NoctisPrivacy {
    pub global: bool,
    pub delete_fields: &'static [&'static str],
    pub clear_fields: &'static [&'static str],
    pub export_fields: &'static [&'static str],
    pub filter: &'static str,
}

macro_rules! noctis_dataset {
    ($table:literal, $name:literal, $module:literal,
     [$($delete:literal),*], [$($clear:literal),*], [$($export:literal),*] $(, $filter:literal)?) => {
        PrivacyDataset {
            key: $table,
            display_name: $name,
            owner_module: $module,
            storage_table: $table,
            subject_fields: &[$($delete,)* $($clear,)*],
            action: noctis_action(&[$($delete),*]),
            is_exportable: true,
            export_key: Some(concat!("noctis.", $table)),
            description: concat!($name, " imported from Noctis"),
            noctis: Some(NoctisPrivacy {
                global: false,
                delete_fields: &[$($delete),*],
                clear_fields: &[$($clear),*],
                export_fields: &[$($export),*],
                filter: concat!("TRUE" $(, " AND ", $filter)?),
            }),
        }
    };
}

macro_rules! noctis_global_dataset {
    ($table:literal, $name:literal, $module:literal,
     $delete:tt, $clear:tt, $export:tt) => {{
        let mut dataset = noctis_dataset!($table, $name, $module, $delete, $clear, $export);
        if let Some(ref mut rule) = dataset.noctis {
            rule.global = true;
        }
        dataset
    }};
}

const fn noctis_action(delete_fields: &[&str]) -> PrivacyAction {
    if delete_fields.is_empty() {
        PrivacyAction::Pseudonymize
    } else {
        PrivacyAction::Delete
    }
}

pub const PRIVACY_DATASETS: &[PrivacyDataset] = &[
    PrivacyDataset {
        key: "member_progress",
        display_name: "Level progression",
        owner_module: "levels",
        storage_table: "member_progress",
        subject_fields: &["user_id"],
        action: PrivacyAction::Delete,
        is_exportable: true,
        export_key: Some("progression"),
        description: "User experience points, level progression and message counters",
        noctis: None,
    },
    PrivacyDataset {
        key: "guild_quotes",
        display_name: "Quotes",
        owner_module: "quotes",
        storage_table: "guild_quotes",
        subject_fields: &["added_by", "author_id"],
        action: PrivacyAction::Delete,
        is_exportable: true,
        export_key: Some("quotes"),
        description: "User submitted or authored quotes within the guild",
        noctis: None,
    },
    PrivacyDataset {
        key: "guild_birthdays",
        display_name: "Birthdays",
        owner_module: "birthdays",
        storage_table: "guild_birthdays",
        subject_fields: &["user_id"],
        action: PrivacyAction::Delete,
        is_exportable: true,
        export_key: Some("birthday"),
        description: "User registered birthday (day, month, optional year)",
        noctis: None,
    },
    PrivacyDataset {
        key: "member_afk",
        display_name: "AFK status",
        owner_module: "afk",
        storage_table: "member_afk",
        subject_fields: &["user_id"],
        action: PrivacyAction::Delete,
        is_exportable: true,
        export_key: Some("afk"),
        description: "User AFK status, reason and timestamp",
        noctis: None,
    },
    PrivacyDataset {
        key: "reaction_role_grants",
        display_name: "Reaction role grants",
        owner_module: "reaction_roles",
        storage_table: "reaction_role_grants",
        subject_fields: &["user_id"],
        action: PrivacyAction::Delete,
        is_exportable: true,
        export_key: Some("reaction_roles"),
        description: "Ledger of active roles granted to user via reactions",
        noctis: None,
    },
    PrivacyDataset {
        key: "moderation_cases",
        display_name: "Moderation cases",
        owner_module: "moderation",
        storage_table: "moderation_cases",
        subject_fields: &["subject_user_id"],
        action: PrivacyAction::Retain {
            days: 365,
            reason: "Server security, sanctions audit and anti-abuse accountability",
        },
        is_exportable: true,
        export_key: Some("moderation_cases"),
        description: "Historical sanctions, warnings, mutes, kicks and bans",
        noctis: None,
    },
    PrivacyDataset {
        key: "audit_logs",
        display_name: "Audit log entries",
        owner_module: "audit",
        storage_table: "audit_logs",
        subject_fields: &["actor_id"],
        action: PrivacyAction::Retain {
            days: 45,
            reason: "Administrative action audit trail and server governance",
        },
        is_exportable: false,
        export_key: None,
        description: "Administrative actions performed by users and moderators",
        noctis: None,
    },
    PrivacyDataset {
        key: "economy_cooldowns",
        display_name: "Economy cooldowns",
        owner_module: "economy",
        storage_table: "economy_cooldowns",
        subject_fields: &["user_id"],
        action: PrivacyAction::Delete,
        is_exportable: false,
        export_key: None,
        description: "Work and crime rate limit cooldown tracking",
        noctis: None,
    },
    PrivacyDataset {
        key: "economy_idempotency",
        display_name: "Economy idempotency",
        owner_module: "economy",
        storage_table: "economy_idempotency",
        subject_fields: &["user_id"],
        action: PrivacyAction::Delete,
        is_exportable: false,
        export_key: None,
        description: "Deduplication keys for recent economy claims and transactions",
        noctis: None,
    },
    noctis_dataset!(
        "discord_users",
        "Discord user profiles",
        "roster",
        ["user_id"],
        [],
        ["username", "display_name", "avatar", "bot", "updated_at"]
    ),
    noctis_dataset!(
        "guild_roster_members",
        "Guild roster members",
        "roster",
        ["user_id"],
        [],
        [
            "nickname",
            "joined_at",
            "role_ids",
            "last_seen_at",
            "left_at",
            "updated_at"
        ]
    ),
    noctis_dataset!(
        "guild_roster_member_roles",
        "Roster role associations",
        "roster",
        ["user_id"],
        [],
        ["role_id"]
    ),
    noctis_dataset!(
        "noctis_pending_jobs",
        "Imported pending reminders",
        "scheduler",
        ["user_id"],
        [],
        ["legacy_id", "job_kind", "run_at", "attempts"]
    ),
    noctis_dataset!(
        "webhook_registry",
        "Webhook creation attribution",
        "webhooks",
        [],
        ["created_by_user_id"],
        ["webhook_id", "channel_id", "created_at", "updated_at"]
    ),
    noctis_dataset!(
        "welcome_recruitment_messages",
        "Welcome recruitment prompts",
        "onboarding",
        ["user_id"],
        [],
        ["channel_id", "message_id", "created_at", "updated_at"]
    ),
    noctis_dataset!(
        "logging_member_state",
        "Member logging snapshots",
        "logging",
        ["user_id"],
        [],
        ["updated_at"]
    ),
    noctis_dataset!(
        "cms_site_settings",
        "Portal branding editor metadata",
        "cms",
        [],
        ["updated_by_user_id"],
        ["updated_at"]
    ),
    noctis_dataset!(
        "archived_messages",
        "Archived messages",
        "archive",
        ["author_user_id"],
        [],
        [
            "message_id",
            "channel_id",
            "created_at",
            "edited_at",
            "deleted_at",
            "expires_at",
            "reply_import_status",
            "had_unverified_embeds"
        ]
    ),
    noctis_dataset!(
        "noctis_guild_message_cache",
        "Archived message preview metadata",
        "archive",
        ["author_user_id"],
        [],
        [
            "message_id",
            "channel_id",
            "created_at",
            "edited_at",
            "deleted",
            "expires_at"
        ]
    ),
    noctis_dataset!(
        "archived_attachments",
        "Archived attachments",
        "archive",
        ["author_user_id"],
        [],
        [
            "message_id",
            "attachment_id",
            "filename",
            "content_type",
            "byte_size",
            "actual_byte_size",
            "source_stored",
            "expires_at"
        ]
    ),
    noctis_dataset!(
        "temp_voice_channels",
        "Temporary voice rooms",
        "temp_voice",
        ["owner_user_id"],
        [],
        [
            "channel_id",
            "creator_channel_id",
            "name",
            "status",
            "created_at",
            "expires_at"
        ]
    ),
    noctis_dataset!(
        "temp_voice_user_profiles",
        "Temporary voice profiles",
        "temp_voice",
        ["user_id"],
        [],
        ["name", "status", "updated_at"]
    ),
    noctis_dataset!(
        "temp_voice_interface_messages",
        "Temporary voice interface attribution",
        "temp_voice",
        [],
        ["posted_by_user_id"],
        ["channel_id", "message_id", "created_at", "updated_at"]
    ),
    noctis_dataset!(
        "temp_voice_permissions",
        "Temporary voice member permissions",
        "temp_voice",
        ["user_id"],
        [],
        ["channel_id", "updated_at"]
    ),
    noctis_dataset!(
        "temp_voice_action_overrides",
        "Temporary voice action overrides",
        "temp_voice",
        ["subject_id"],
        [],
        ["action", "subject_kind"],
        "subject_kind = 'user'"
    ),
    noctis_dataset!(
        "temp_voice_events",
        "Temporary voice activity",
        "temp_voice",
        [],
        ["actor_user_id", "target_user_id"],
        ["legacy_id", "channel_id", "event_kind", "created_at"]
    ),
    noctis_dataset!(
        "voice_state_cache",
        "Cached voice presence",
        "voice",
        ["user_id"],
        [],
        ["channel_id", "joined_at", "updated_at"]
    ),
    noctis_dataset!(
        "voice_affinity",
        "Shared voice time",
        "voice",
        ["first_user_id", "second_user_id"],
        [],
        ["shared_seconds", "updated_at"]
    ),
    noctis_dataset!(
        "modmail_threads",
        "Modmail threads",
        "modmail",
        ["user_id"],
        [],
        [
            "legacy_id",
            "channel_id",
            "status",
            "created_at",
            "closed_at"
        ]
    ),
    noctis_dataset!(
        "modmail_messages",
        "Modmail messages",
        "modmail",
        ["author_user_id"],
        [],
        ["legacy_id", "thread_id", "created_at"]
    ),
    noctis_dataset!(
        "member_xp_details",
        "Text and voice progression",
        "levels",
        ["user_id"],
        [],
        [
            "text_xp",
            "voice_xp",
            "level",
            "message_count",
            "voice_seconds",
            "last_xp_at",
            "updated_at"
        ]
    ),
    noctis_dataset!(
        "member_xp_snapshots",
        "Historical experience snapshots",
        "levels",
        ["user_id"],
        [],
        [
            "snapshot_date",
            "text_xp",
            "voice_xp",
            "level",
            "message_count",
            "voice_seconds"
        ]
    ),
    noctis_dataset!(
        "xp_events",
        "Experience events",
        "levels",
        ["user_id"],
        [],
        ["legacy_id", "kind", "amount", "created_at"]
    ),
    noctis_dataset!(
        "economy_bank_balances",
        "Bank balances",
        "economy",
        ["user_id"],
        [],
        ["balance", "updated_at"]
    ),
    noctis_dataset!(
        "economy_ledger",
        "Economy ledger",
        "economy",
        ["user_id"],
        ["counterparty_user_id"],
        [
            "legacy_id",
            "wallet_delta",
            "bank_delta",
            "kind",
            "created_at"
        ]
    ),
    noctis_dataset!(
        "reputation_events",
        "Reputation events",
        "reputation",
        ["giver_user_id", "recipient_user_id"],
        [],
        ["legacy_id", "amount", "created_at"]
    ),
    noctis_dataset!(
        "daily_blessing_recipients",
        "Blessing delivery history",
        "daily_blessing",
        ["user_id"],
        [],
        ["message_id", "delivered_at"]
    ),
    noctis_dataset!(
        "carry_lfg_requests",
        "Group finder requests",
        "carry_lfg",
        ["user_id"],
        [],
        [
            "legacy_id",
            "channel_id",
            "message_id",
            "game",
            "activity",
            "status",
            "created_at",
            "closed_at",
            "expires_at"
        ]
    ),
    noctis_dataset!(
        "carry_lfg_claims",
        "Group finder claims",
        "carry_lfg",
        ["user_id"],
        [],
        ["request_id", "claimed_at"]
    ),
    noctis_dataset!(
        "community_member_profiles",
        "Community member profiles",
        "community",
        ["user_id"],
        [],
        ["updated_at"]
    ),
    noctis_dataset!(
        "community_game_members",
        "Community game memberships",
        "community",
        ["user_id"],
        [],
        ["game_key", "joined_at"]
    ),
    noctis_dataset!(
        "community_applications",
        "Community applications",
        "community",
        ["user_id"],
        ["reviewer_user_id"],
        [
            "legacy_id",
            "game_key",
            "status",
            "created_at",
            "reviewed_at"
        ]
    ),
    noctis_dataset!(
        "community_events",
        "Community event organization",
        "community",
        [],
        ["organizer_user_id"],
        ["legacy_id", "game_key", "title", "starts_at", "ends_at"]
    ),
    noctis_dataset!(
        "community_event_signups",
        "Community event signups",
        "community",
        ["user_id"],
        [],
        ["event_id", "signup_status", "signed_up_at"]
    ),
    noctis_dataset!(
        "community_squads",
        "Community squad leadership",
        "community",
        [],
        ["leader_user_id"],
        ["legacy_id", "game_key", "name", "created_at"]
    ),
    noctis_dataset!(
        "community_squad_members",
        "Community squad memberships",
        "community",
        ["user_id"],
        [],
        ["squad_id", "joined_at"]
    ),
    noctis_dataset!(
        "community_staff_shifts",
        "Community staff shifts",
        "community",
        ["user_id"],
        [],
        ["legacy_id", "starts_at", "ends_at"]
    ),
    noctis_dataset!(
        "custom_commands",
        "Custom command authorship",
        "custom_commands",
        [],
        ["created_by_user_id"],
        ["name", "updated_at"]
    ),
    noctis_dataset!(
        "linked_accounts",
        "Self-reported PoE profiles",
        "memberlinks",
        ["discord_user_id"],
        [],
        ["provider", "provider_subject"],
        r#"provider IN ('poe_account', 'poe_ninja') AND synced_role_id IS NULL AND attributes @> '{"self_reported": true}'::jsonb AND attributes -> 'verified' IS DISTINCT FROM 'true'::jsonb"#
    ),
    noctis_dataset!(
        "poe_price_watchlist",
        "Price watches",
        "poe",
        ["user_id"],
        [],
        [
            "game",
            "league",
            "item_key",
            "threshold",
            "created_at",
            "direction",
            "enabled",
            "matched",
            "triggered_at",
            "notification_price",
            "notification_claimed_for",
            "notification_outcome"
        ]
    ),
    noctis_dataset!(
        "poe_builds",
        "Path of Exile builds",
        "poe",
        ["user_id"],
        [],
        ["game", "league", "legacy_id", "title", "updated_at"]
    ),
    noctis_dataset!(
        "poe_build_snapshots",
        "Path of Exile build snapshots",
        "poe",
        ["user_id"],
        [],
        ["build_id", "revision", "created_at"]
    ),
    noctis_dataset!(
        "pob_builds",
        "Path of Building projects",
        "pob",
        ["user_id"],
        [],
        [
            "game",
            "league",
            "legacy_id",
            "title",
            "visibility",
            "created_at",
            "updated_at"
        ]
    ),
    noctis_dataset!(
        "pob_build_versions",
        "Path of Building versions",
        "pob",
        ["author_user_id"],
        [],
        ["build_id", "version", "created_at"]
    ),
    noctis_dataset!(
        "pob_proposals",
        "Path of Building proposals",
        "pob",
        ["user_id"],
        [],
        ["legacy_id", "build_id", "status", "created_at"]
    ),
    noctis_dataset!(
        "pob_comments",
        "Path of Building comments",
        "pob",
        ["user_id"],
        [],
        ["legacy_id", "build_id", "created_at"]
    ),
    noctis_dataset!(
        "pob_reactions",
        "Path of Building reactions",
        "pob",
        ["user_id"],
        [],
        ["build_id", "emoji_key", "created_at"]
    ),
    noctis_dataset!(
        "pob_storage_usage",
        "Path of Building storage usage",
        "pob",
        ["user_id"],
        [],
        ["byte_size", "updated_at"]
    ),
    noctis_dataset!(
        "pob_user_files",
        "Path of Building files",
        "pob",
        ["user_id"],
        [],
        ["legacy_id", "filename", "byte_size", "created_at"]
    ),
    noctis_dataset!(
        "pob_poe_oauth_tokens",
        "Game account authorization",
        "pob",
        ["user_id"],
        [],
        ["expires_at", "updated_at"]
    ),
    noctis_dataset!(
        "cms_posts",
        "Editorial post authorship",
        "cms",
        [],
        ["author_user_id"],
        [
            "legacy_id",
            "slug",
            "title",
            "status",
            "created_at",
            "updated_at",
            "published_at"
        ]
    ),
    noctis_dataset!(
        "cms_post_revisions",
        "Editorial post revisions",
        "cms",
        [],
        ["editor_user_id"],
        ["post_id", "revision", "title", "created_at"]
    ),
    noctis_dataset!(
        "cms_media",
        "Media uploads",
        "cms",
        [],
        ["uploader_user_id"],
        [
            "legacy_id",
            "filename",
            "content_type",
            "byte_size",
            "created_at"
        ]
    ),
    noctis_dataset!(
        "cms_audit",
        "Editorial audit activity",
        "cms",
        [],
        ["actor_user_id"],
        ["legacy_id", "event_kind", "created_at"]
    ),
    noctis_dataset!(
        "discord_cms_interaction_logs",
        "Discord editorial interactions",
        "cms",
        ["user_id"],
        [],
        ["interaction_id", "template_id", "event_kind", "created_at"]
    ),
    noctis_dataset!(
        "knowledge_pages",
        "Wiki page authorship",
        "knowledge",
        [],
        [
            "author_user_id",
            "source_updated_by_user_id",
            "source_published_by_user_id"
        ],
        [
            "legacy_id",
            "slug",
            "title",
            "status",
            "created_at",
            "updated_at",
            "published_at"
        ]
    ),
    noctis_dataset!(
        "knowledge_page_revisions",
        "Wiki page revisions",
        "knowledge",
        [],
        ["editor_user_id"],
        ["page_id", "revision", "title", "created_at"]
    ),
    noctis_dataset!(
        "knowledge_editors",
        "Wiki editorial permissions",
        "knowledge",
        ["user_id"],
        ["source_granted_by_user_id"],
        ["permission", "granted_at"]
    ),
    noctis_dataset!(
        "knowledge_audit",
        "Wiki audit activity",
        "knowledge",
        [],
        ["actor_user_id"],
        ["legacy_id", "event_kind", "created_at"]
    ),
    noctis_global_dataset!(
        "noctis_unscoped_archive",
        "Unscoped archived messages",
        "archive",
        ["author_user_id"],
        [],
        [
            "message_id",
            "created_at",
            "edited_at",
            "deleted_at",
            "expires_at"
        ]
    ),
    noctis_global_dataset!(
        "noctis_global_users",
        "Global Discord profile",
        "accounts",
        ["user_id"],
        [],
        [
            "user_id",
            "username",
            "global_name",
            "avatar_hash",
            "bot",
            "created_at",
            "updated_at"
        ]
    ),
    noctis_global_dataset!(
        "noctis_blessing_pending_delivery",
        "Unresolved Daily Blessing delivery",
        "daily_blessing",
        [],
        ["recipient_id"],
        ["guild_id", "scheduled_for", "civil_day", "created_at"]
    ),
    noctis_global_dataset!(
        "noctis_global_blessing_recipients",
        "Global Daily Blessing totals",
        "daily_blessing",
        ["user_id"],
        [],
        ["user_id", "times_blessed", "last_blessed_at"]
    ),
    noctis_global_dataset!(
        "noctis_global_pob_builds",
        "Global PoB cloud builds",
        "pob_planner",
        ["user_id"],
        ["forked_from_user_id"],
        [
            "legacy_id",
            "title",
            "game",
            "build_code",
            "notes",
            "visibility",
            "created_at",
            "updated_at"
        ]
    ),
    noctis_global_dataset!(
        "noctis_global_pob_versions",
        "Global PoB build revisions",
        "pob_planner",
        [],
        ["author_id"],
        [
            "legacy_id",
            "build_id",
            "version_no",
            "source",
            "created_at"
        ]
    ),
    noctis_global_dataset!(
        "noctis_global_pob_storage",
        "Global PoB storage and quotas",
        "pob_planner",
        ["user_id"],
        [],
        [
            "user_id",
            "build_count",
            "head_bytes",
            "history_bytes",
            "file_count",
            "file_bytes",
            "proposal_count",
            "proposal_bytes",
            "comment_count",
            "comment_bytes",
            "quota_bytes",
            "build_quota",
            "file_quota",
            "proposal_quota",
            "comment_quota",
            "updated_at"
        ]
    ),
];

pub fn get_dataset_by_key(key: &str) -> Option<&'static PrivacyDataset> {
    PRIVACY_DATASETS.iter().find(|ds| ds.key == key)
}

pub(crate) fn guild_datasets() -> impl Iterator<Item = &'static PrivacyDataset> {
    PRIVACY_DATASETS
        .iter()
        .filter(|dataset| !dataset.noctis.as_ref().is_some_and(|rule| rule.global))
}

pub fn list_exportable_datasets() -> impl Iterator<Item = &'static PrivacyDataset> {
    PRIVACY_DATASETS.iter().filter(|ds| ds.is_exportable)
}

pub fn list_deletable_datasets() -> impl Iterator<Item = &'static PrivacyDataset> {
    PRIVACY_DATASETS
        .iter()
        .filter(|ds| matches!(ds.action, PrivacyAction::Delete))
}

pub fn list_retained_datasets() -> impl Iterator<Item = &'static PrivacyDataset> {
    PRIVACY_DATASETS
        .iter()
        .filter(|ds| matches!(ds.action, PrivacyAction::Retain { .. }))
}

pub fn build_default_retained_notices() -> Vec<RetainedRecordNotice> {
    PRIVACY_DATASETS
        .iter()
        .filter_map(|ds| match ds.action {
            PrivacyAction::Retain { days, reason } => Some(RetainedRecordNotice {
                entity: ds.display_name.to_string(),
                reason: reason.to_string(),
                retention_policy: format!("{days} days"),
            }),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_privacy_datasets_have_unique_keys() {
        let mut keys = std::collections::HashSet::new();
        for ds in PRIVACY_DATASETS {
            assert!(
                keys.insert(ds.key),
                "Duplicate privacy dataset key: {}",
                ds.key
            );
        }
    }

    #[test]
    fn test_exportable_datasets_have_export_keys() {
        for ds in list_exportable_datasets() {
            assert!(
                ds.export_key.is_some(),
                "Exportable dataset {} must specify export_key",
                ds.key
            );
        }
    }

    #[test]
    fn test_quotes_covers_both_added_by_and_author_id() {
        let quotes = get_dataset_by_key("guild_quotes").expect("guild_quotes dataset");
        assert!(quotes.subject_fields.contains(&"added_by"));
        assert!(quotes.subject_fields.contains(&"author_id"));
    }

    #[test]
    fn test_retained_notices_generation() {
        let notices = build_default_retained_notices();
        assert_eq!(notices.len(), 2);
        assert!(notices.iter().any(|n| n.entity == "Moderation cases"));
        assert!(notices.iter().any(|n| n.entity == "Audit log entries"));
    }
}
