use crate::datetime::Timestamp;
#[cfg(test)]
use crate::datetime::days;
use jiff::SignedDuration;
use jiff::civil::Date;
pub(crate) mod community_progression;
mod memory;
pub(crate) mod noctis_economy;

mod postgres;

mod noctis;
pub(crate) mod noctis_archive_media;
mod noctis_global;
mod noctis_poe2;
mod noctis_recurring;
mod noctis_reference;
mod noctis_unscoped_archive;
#[cfg(test)]
mod policy_tests;
mod progression;

pub use noctis::{MemberXpSnapshot, NoctisUserData};
pub use noctis_archive_media::NoctisArchiveReply;
pub use noctis_global::NoctisGlobalPobBuild;
pub use noctis_poe2::{
    NoctisExclusionSet, NoctisMetaPoint, NoctisPoe2Quote, NoctisPoe2Tier, NoctisReconstructedBuild,
    NoctisSystemRecipe,
};
pub use noctis_reference::{NoctisBackfillRun, NoctisCommunityGame};
pub use noctis_unscoped_archive::NoctisUnscopedMessage;

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use serde_json::Value;

use uuid::Uuid;

pub use memory::MemoryStore;

pub use postgres::{PostgresStore, run_safe_migrations};

pub use crate::policy::CommandPolicyRule;

pub use crate::duty::{
    DutyReconcileOutcome, DutyTimeRange, ModeratorDutyProfile, ModeratorDutyRoleGrant,
    ModeratorDutySettings, ModeratorDutyState, RecurringSchedule, StaffAudience,
};

pub use crate::recruitment::{
    CandidateApplicationView, RecruitmentApplication, RecruitmentQuestion, RecruitmentReview,
    RecruitmentRoleFulfillment, RecruitmentTrack, RecruitmentTrackConfig, StaffApplicationView,
    SubmittedAnswer, TransitionApplicationParams,
};

pub use crate::help_forum::{HelpForumConfig, HelpForumSession, HelpForumStats};

pub use crate::asset_analytics::{
    AssetInventoryItem, AssetKind, AssetUsageDaily, AssetUsageStat, AssetUsageSummary,
};

pub use progression::{
    CoinTransfer, CoinTransferOutcome, CrimeClaimOutcome, DailyClaimOutcome, MemberProgress,
    ProgressMetric, ReputationGrantOutcome, WORK_JOBS, WorkClaimOutcome, XpAward, level_for_xp,
    total_xp_for_level,
};

#[allow(clippy::large_enum_variant)]
#[derive(Clone)]
pub enum Storage {
    Memory(MemoryStore),

    Postgres(PostgresStore),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FinishGiveawayOutcome {
    Finished(Vec<String>),
    AlreadyEnded(Vec<String>),
}

#[derive(Clone, Debug)]
pub struct UpdateModuleSettingsParams<'a> {
    pub guild_id: &'a str,

    pub module_id: &'a str,

    pub enabled: bool,

    pub config: Value,

    pub actor_id: Option<&'a str>,

    pub audit_event: &'a str,

    pub audit_data: Value,
}

#[derive(Clone, Debug)]
pub struct AdjustMemberProgressParams<'a> {
    pub guild_id: &'a str,

    pub user_id: &'a str,

    pub xp_delta: i64,

    pub coins_delta: i64,

    pub reputation_delta: i64,

    pub actor_id: Option<&'a str>,

    pub reason: Option<&'a str>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UserErasureReport {
    pub user_id: String,
    pub guild_id: String,
    pub progression_erased: bool,
    pub related_records_erased: usize,
    pub retained_records: Vec<RetainedRecordNotice>,
    pub erased_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RetainedRecordNotice {
    pub entity: String,
    pub reason: String,
    pub retention_policy: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct GuildModuleSettings {
    pub guild_id: String,

    pub module_id: String,

    pub enabled: bool,

    pub config: Value,

    pub updated_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct AuditLogEntry {
    pub id: i64,

    pub guild_id: Option<String>,

    pub actor_id: Option<String>,

    pub module_id: String,

    pub event: String,

    pub data: Value,

    pub created_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct ModerationExecutionIntent {
    pub id: Uuid,

    pub interaction_id: Option<String>,

    pub guild_id: String,

    pub user_id: String,

    pub kind: String,

    pub step: String,

    pub reason: Option<String>,

    pub error: Option<String>,

    pub created_at: Timestamp,

    pub updated_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct ModuleDraftConfig {
    pub guild_id: String,

    pub module_id: String,

    pub config_json: Value,

    pub updated_by: String,

    pub updated_at: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CreateAppealOutcome {
    Created(Uuid),
    AlreadyPending(Uuid),
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct ModerationAppeal {
    pub id: Uuid,

    pub guild_id: String,

    pub case_number: i64,

    pub user_id: String,

    pub status: String,

    pub reason: String,

    pub evidence_url: Option<String>,

    pub staff_notes: Option<String>,

    pub created_at: Timestamp,

    pub updated_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct TimedRoleGrant {
    pub id: Uuid,

    pub guild_id: String,

    pub user_id: String,

    pub role_id: String,

    pub expires_at: Timestamp,

    pub created_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct ServerSnapshot {
    pub id: Uuid,

    pub guild_id: String,

    pub name: String,

    pub snapshot_json: Value,

    pub created_by: String,

    pub created_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct CustomAutomation {
    pub id: Uuid,

    pub guild_id: String,

    pub name: String,

    pub trigger_type: String,

    pub conditions_json: Value,

    pub actions_json: Value,

    pub enabled: bool,

    pub created_at: Timestamp,

    pub updated_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct StickyMessage {
    pub guild_id: String,

    pub channel_id: String,

    pub message_id: String,

    pub content: String,

    pub cooldown_seconds: i32,

    pub last_updated_at: Timestamp,

    #[serde(default)]
    pub last_posted_message_id: Option<String>,

    #[serde(default)]
    pub last_bumped_at: Option<Timestamp>,

    #[serde(default)]
    #[sqlx(default)]
    pub generation: i64,

    #[serde(default = "uuid::Uuid::new_v4")]
    #[sqlx(default)]
    pub config_revision: Uuid,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct CommunityPoll {
    pub id: Uuid,

    pub guild_id: String,

    pub channel_id: String,

    pub question: String,

    pub options_json: Value,

    pub tallies_json: Value,

    pub is_anonymous: bool,

    pub expires_at: Timestamp,

    pub created_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct Giveaway {
    pub id: Uuid,

    pub guild_id: String,

    pub channel_id: String,

    pub prize: String,

    pub winners_count: i32,

    pub participants_json: Value,

    pub winners_json: Value,

    pub ended: bool,

    pub expires_at: Timestamp,

    pub created_at: Timestamp,

    pub created_by_user_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct TagRecord {
    pub name: String,
    pub content: String,
    pub author_id: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, sqlx::FromRow)]
pub struct ReactionRoleBinding {
    pub id: Uuid,
    pub guild_id: String,
    pub channel_id: Option<String>,
    pub message_id: String,
    pub emoji_key: String,
    pub role_id: String,
    pub created_by: Option<String>,
    pub created_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, sqlx::FromRow)]
pub struct ReactionRoleGrant {
    pub id: Uuid,
    pub guild_id: String,
    pub user_id: String,
    pub role_id: String,
    pub binding_id: Uuid,
    pub granted_by_bot: bool,
    pub created_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReleaseReactionRoleGrantOutcome {
    pub grant_existed: bool,
    pub granted_by_bot: bool,
    pub remaining_active_sources: usize,
    pub should_revoke_role: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, sqlx::FromRow)]
pub struct QuoteRecord {
    pub id: Uuid,
    pub guild_id: String,
    pub added_by: String,
    pub author_id: String,
    pub body: String,
    pub created_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, sqlx::FromRow)]
pub struct BirthdayRecord {
    pub guild_id: String,
    pub user_id: String,
    pub month: i16,
    pub day: i16,
    pub updated_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, sqlx::FromRow)]
pub struct AfkRecord {
    pub guild_id: String,
    pub user_id: String,
    pub reason: String,
    pub set_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct StarboardEntry {
    pub guild_id: String,

    pub source_channel_id: String,

    pub source_message_id: String,

    pub starboard_message_id: String,

    pub reaction_count: i32,

    pub created_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct StoreItem {
    pub id: Uuid,

    pub guild_id: String,

    pub name: String,

    pub description: String,

    pub price: i64,

    pub role_id: Option<String>,

    pub stock: Option<i32>,

    pub created_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct StorePurchase {
    pub id: Uuid,

    pub guild_id: String,

    pub user_id: String,

    pub item_id: Uuid,

    pub price_paid: i64,

    pub role_id: Option<String>,

    pub fulfillment_status: String,

    pub failure_reason: Option<String>,

    pub fulfilled_at: Option<Timestamp>,

    #[serde(default)]
    #[sqlx(default)]
    pub lease_expires_at: Option<Timestamp>,

    pub created_at: Timestamp,
}

pub const MAX_STORE_ITEMS_PER_GUILD: usize = 500;
pub const MAX_STORE_ITEM_NAME_LEN: usize = 100;
pub const MAX_STORE_ITEM_DESCRIPTION_LEN: usize = 1000;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StoreItemsPage {
    pub items: Vec<StoreItem>,
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreItemCursor {
    pub guild_id: String,
    pub created_at: Timestamp,
    pub id: Uuid,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StorePurchasesPage {
    pub purchases: Vec<StorePurchase>,
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorePurchaseCursor {
    pub guild_id: Option<String>,
    pub user_id: Option<String>,
    pub created_at: Timestamp,
    pub id: Uuid,
}

fn base64url_encode_store_cursor(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity((input.len() * 4).div_ceil(3));
    let mut i = 0;
    while i < input.len() {
        let b0 = input[i] as u32;
        let b1 = if i + 1 < input.len() {
            input[i + 1] as u32
        } else {
            0
        };
        let b2 = if i + 2 < input.len() {
            input[i + 2] as u32
        } else {
            0
        };
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if i + 1 < input.len() {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        }
        if i + 2 < input.len() {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        }
        i += 3;
    }
    out
}

fn base64url_decode_store_cursor(input: &str) -> anyhow::Result<Vec<u8>> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let mut table = [0xFFu8; 256];
    for (i, c) in b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"
        .iter()
        .enumerate()
    {
        table[*c as usize] = i as u8;
    }
    table[b'+' as usize] = 62;
    table[b'/' as usize] = 63;

    let bytes: Vec<u8> = trimmed.bytes().filter(|&b| b != b'=').collect();
    let mut out = Vec::with_capacity((bytes.len() * 3) / 4 + 1);
    let mut i = 0;
    while i < bytes.len() {
        let rem = bytes.len() - i;
        if rem == 1 {
            return Err(anyhow::anyhow!("Invalid base64 length"));
        }
        let b0 = table[bytes[i] as usize];
        let b1 = table[bytes[i + 1] as usize];
        if b0 == 0xFF || b1 == 0xFF {
            return Err(anyhow::anyhow!("Invalid base64 character"));
        }
        out.push((b0 << 2) | (b1 >> 4));

        if rem >= 3 {
            let b2 = table[bytes[i + 2] as usize];
            if b2 == 0xFF {
                return Err(anyhow::anyhow!("Invalid base64 character"));
            }
            out.push((b1 << 4) | (b2 >> 2));

            if rem >= 4 {
                let b3 = table[bytes[i + 3] as usize];
                if b3 == 0xFF {
                    return Err(anyhow::anyhow!("Invalid base64 character"));
                }
                out.push((b2 << 6) | b3);
                i += 4;
            } else {
                i += 3;
            }
        } else {
            i += 2;
        }
    }
    Ok(out)
}

/// Encodes a store purchases keyset pagination cursor binding `guild_id`, optional `user_id`, `created_at`, and `id`.
pub fn encode_store_purchase_cursor(
    guild_id: &str,
    user_id: Option<&str>,
    created_at: &Timestamp,
    id: &Uuid,
) -> String {
    let payload = format!(
        "v1|{}|{}|{}|{}",
        guild_id.trim(),
        user_id.map(str::trim).unwrap_or("*"),
        created_at.to_rfc3339(),
        id
    );
    base64url_encode_store_cursor(payload.as_bytes())
}

/// Decodes and validates a store purchases pagination cursor.
pub fn decode_store_purchase_cursor(cursor: &str) -> anyhow::Result<StorePurchaseCursor> {
    let trimmed = cursor.trim();
    if trimmed.is_empty() {
        return Err(anyhow::anyhow!("Cursor cannot be empty"));
    }
    if trimmed.len() > 512 {
        return Err(anyhow::anyhow!("Cursor exceeds maximum allowed length"));
    }

    let decoded_str = match base64url_decode_store_cursor(trimmed) {
        Ok(bytes) => String::from_utf8(bytes).unwrap_or_else(|_| trimmed.to_string()),
        Err(_) => trimmed.to_string(),
    };

    let s = decoded_str.trim();

    // 1. "v1|guild_id|user_id|timestamp|uuid"
    if let Some(rest) = s.strip_prefix("v1|") {
        let parts: Vec<&str> = rest.split('|').collect();
        if parts.len() == 4 {
            let guild_id = parts[0].trim().to_string();
            let user_id = if parts[1] == "*" || parts[1].trim().is_empty() {
                None
            } else {
                Some(parts[1].trim().to_string())
            };
            let created_at = Timestamp::parse_rfc3339(parts[2].trim())
                .or_else(|_| {
                    parts[2]
                        .trim()
                        .parse::<i64>()
                        .ok()
                        .and_then(|ms| Timestamp::from_millisecond(ms).ok())
                        .ok_or_else(|| anyhow::anyhow!("invalid timestamp"))
                })
                .map_err(|e| anyhow::anyhow!("Failed to parse cursor timestamp: {e}"))?;
            let id = Uuid::parse_str(parts[3].trim())
                .map_err(|e| anyhow::anyhow!("Failed to parse cursor UUID: {e}"))?;
            return Ok(StorePurchaseCursor {
                guild_id: if guild_id.is_empty() {
                    None
                } else {
                    Some(guild_id)
                },
                user_id,
                created_at,
                id,
            });
        }
    }

    // 2. "guild_id|user_id|timestamp|uuid"
    let parts: Vec<&str> = s.split('|').collect();
    if parts.len() == 4 {
        let guild_id = parts[0].trim().to_string();
        let user_id = if parts[1] == "*" || parts[1].trim().is_empty() {
            None
        } else {
            Some(parts[1].trim().to_string())
        };
        let created_at = Timestamp::parse_rfc3339(parts[2].trim())
            .or_else(|_| {
                parts[2]
                    .trim()
                    .parse::<i64>()
                    .ok()
                    .and_then(|ms| Timestamp::from_millisecond(ms).ok())
                    .ok_or_else(|| anyhow::anyhow!("invalid timestamp"))
            })
            .map_err(|e| anyhow::anyhow!("Failed to parse cursor timestamp: {e}"))?;
        let id = Uuid::parse_str(parts[3].trim())
            .map_err(|e| anyhow::anyhow!("Failed to parse cursor UUID: {e}"))?;
        return Ok(StorePurchaseCursor {
            guild_id: if guild_id.is_empty() {
                None
            } else {
                Some(guild_id)
            },
            user_id,
            created_at,
            id,
        });
    }

    // 3. "timestamp|uuid"
    if parts.len() == 2 {
        let created_at = Timestamp::parse_rfc3339(parts[0].trim())
            .or_else(|_| {
                parts[0]
                    .trim()
                    .parse::<i64>()
                    .ok()
                    .and_then(|ms| Timestamp::from_millisecond(ms).ok())
                    .ok_or_else(|| anyhow::anyhow!("invalid timestamp"))
            })
            .map_err(|e| anyhow::anyhow!("Failed to parse cursor timestamp: {e}"))?;
        let id = Uuid::parse_str(parts[1].trim())
            .map_err(|e| anyhow::anyhow!("Failed to parse cursor UUID: {e}"))?;
        return Ok(StorePurchaseCursor {
            guild_id: None,
            user_id: None,
            created_at,
            id,
        });
    }

    // 4. "timestamp:uuid"
    if let Some((left, right)) = s.rsplit_once(':')
        && let Ok(id) = Uuid::parse_str(right.trim())
    {
        let created_at = Timestamp::parse_rfc3339(left.trim())
            .or_else(|_| {
                left.trim()
                    .parse::<i64>()
                    .ok()
                    .and_then(|ms| Timestamp::from_millisecond(ms).ok())
                    .ok_or_else(|| anyhow::anyhow!("invalid timestamp"))
            })
            .map_err(|e| anyhow::anyhow!("Failed to parse cursor timestamp: {e}"))?;
        return Ok(StorePurchaseCursor {
            guild_id: None,
            user_id: None,
            created_at,
            id,
        });
    }

    Err(anyhow::anyhow!("Unrecognized cursor format"))
}

/// Encodes a store items keyset pagination cursor binding `guild_id`, `created_at`, and `id`.
pub fn encode_store_item_cursor(guild_id: &str, created_at: &Timestamp, id: &Uuid) -> String {
    let payload = format!("v1|{}|{}|{}", guild_id.trim(), created_at.to_rfc3339(), id);
    base64url_encode_store_cursor(payload.as_bytes())
}

/// Decodes and validates a store items pagination cursor.
pub fn decode_store_item_cursor(cursor: &str) -> anyhow::Result<StoreItemCursor> {
    let trimmed = cursor.trim();
    if trimmed.is_empty() {
        anyhow::bail!("empty cursor");
    }

    let decoded = base64url_decode_store_cursor(trimmed)
        .map_err(|e| anyhow::anyhow!("invalid base64url encoding for store item cursor: {e}"))?;
    let payload = String::from_utf8(decoded)
        .map_err(|e| anyhow::anyhow!("cursor is not valid UTF-8: {e}"))?;
    let parts: Vec<&str> = payload.split('|').collect();
    if parts.len() != 4 || parts[0] != "v1" {
        anyhow::bail!("invalid store item cursor format: expected v1 format");
    }
    let guild_id = parts[1].trim().to_string();
    if guild_id.is_empty() {
        anyhow::bail!("store item cursor missing guild_id");
    }
    let created_at = Timestamp::parse_rfc3339(parts[2].trim())
        .map_err(|e| anyhow::anyhow!("Failed to parse cursor timestamp: {e}"))?;
    let id = Uuid::parse_str(parts[3].trim())
        .map_err(|e| anyhow::anyhow!("Failed to parse cursor UUID: {e}"))?;

    Ok(StoreItemCursor {
        guild_id,
        created_at,
        id,
    })
}

/// Encodes a social publication drafts keyset pagination cursor binding `guild_id`, `status`, `created_at`, and `id`.
pub fn encode_social_draft_cursor(
    guild_id: &str,
    status: Option<&str>,
    created_at: &Timestamp,
    id: &Uuid,
) -> String {
    let status_str = status.unwrap_or("");
    let payload = format!(
        "v1|{}|{}|{}|{}",
        guild_id.trim(),
        status_str.trim(),
        created_at.to_rfc3339(),
        id
    );
    base64url_encode_store_cursor(payload.as_bytes())
}

/// Decodes and validates a social publication drafts pagination cursor.
pub fn decode_social_draft_cursor(cursor: &str) -> anyhow::Result<SocialDraftCursor> {
    let trimmed = cursor.trim();
    if trimmed.is_empty() {
        anyhow::bail!("empty cursor");
    }

    let decoded = base64url_decode_store_cursor(trimmed)
        .map_err(|e| anyhow::anyhow!("invalid base64url encoding for social draft cursor: {e}"))?;
    let payload = String::from_utf8(decoded)
        .map_err(|e| anyhow::anyhow!("cursor is not valid UTF-8: {e}"))?;
    let parts: Vec<&str> = payload.split('|').collect();
    if parts.len() != 5 || parts[0] != "v1" {
        anyhow::bail!("invalid social draft cursor format: expected v1 format");
    }
    let guild_id = parts[1].trim().to_string();
    if guild_id.is_empty() {
        anyhow::bail!("social draft cursor missing guild_id");
    }
    let status = if parts[2].trim().is_empty() {
        None
    } else {
        Some(parts[2].trim().to_string())
    };
    let created_at = Timestamp::parse_rfc3339(parts[3].trim())
        .map_err(|e| anyhow::anyhow!("Failed to parse cursor timestamp: {e}"))?;
    let id = Uuid::parse_str(parts[4].trim())
        .map_err(|e| anyhow::anyhow!("Failed to parse cursor UUID: {e}"))?;

    Ok(SocialDraftCursor {
        guild_id,
        status,
        created_at,
        id,
    })
}

pub const MAX_SCHEDULED_EVENTS_PER_GUILD: usize = 500;
pub const MAX_SCHEDULED_EVENT_TITLE_CHARS: usize = 200;
pub const MAX_SCHEDULED_EVENT_TITLE_BYTES: usize = 800;
pub const MAX_SCHEDULED_EVENT_DESCRIPTION_CHARS: usize = 4_000;
pub const MAX_SCHEDULED_EVENT_DESCRIPTION_BYTES: usize = 16 * 1024;
pub const DEFAULT_SCHEDULED_EVENTS_PAGE_LIMIT: usize = 25;
pub const MAX_SCHEDULED_EVENTS_PAGE_LIMIT: usize = 100;

pub fn validate_scheduled_event_content(
    title: &str,
    description: &str,
) -> anyhow::Result<(String, String)> {
    let trimmed_title = title.trim();
    if trimmed_title.is_empty() {
        anyhow::bail!("title cannot be empty or whitespace only");
    }
    if trimmed_title.chars().count() > MAX_SCHEDULED_EVENT_TITLE_CHARS {
        anyhow::bail!(
            "title exceeds maximum length of {} characters",
            MAX_SCHEDULED_EVENT_TITLE_CHARS
        );
    }
    if trimmed_title.len() > MAX_SCHEDULED_EVENT_TITLE_BYTES {
        anyhow::bail!(
            "title exceeds maximum byte length of {} bytes",
            MAX_SCHEDULED_EVENT_TITLE_BYTES
        );
    }

    let trimmed_desc = description.trim();
    if trimmed_desc.chars().count() > MAX_SCHEDULED_EVENT_DESCRIPTION_CHARS {
        anyhow::bail!(
            "description exceeds maximum length of {} characters",
            MAX_SCHEDULED_EVENT_DESCRIPTION_CHARS
        );
    }
    if trimmed_desc.len() > MAX_SCHEDULED_EVENT_DESCRIPTION_BYTES {
        anyhow::bail!(
            "description exceeds maximum byte length of {} bytes",
            MAX_SCHEDULED_EVENT_DESCRIPTION_BYTES
        );
    }

    Ok((trimmed_title.to_string(), trimmed_desc.to_string()))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScheduledEventsPage {
    pub items: Vec<ScheduledEvent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScheduledEventCursor {
    pub guild_id: String,
    pub start_time: Timestamp,
    pub id: Uuid,
}

/// Encodes a scheduled events keyset pagination cursor binding `guild_id`, `start_time`, and `id`.
pub fn encode_scheduled_event_cursor(guild_id: &str, start_time: &Timestamp, id: &Uuid) -> String {
    let payload = format!("v1|{}|{}|{}", guild_id.trim(), start_time.to_rfc3339(), id);
    base64url_encode_store_cursor(payload.as_bytes())
}

/// Decodes and validates a scheduled events pagination cursor.
pub fn decode_scheduled_event_cursor(cursor: &str) -> anyhow::Result<ScheduledEventCursor> {
    let trimmed = cursor.trim();
    if trimmed.is_empty() {
        anyhow::bail!("empty cursor");
    }

    let decoded = base64url_decode_store_cursor(trimmed).map_err(|e| {
        anyhow::anyhow!("invalid base64url encoding for scheduled event cursor: {e}")
    })?;
    let payload = String::from_utf8(decoded)
        .map_err(|e| anyhow::anyhow!("cursor is not valid UTF-8: {e}"))?;
    let parts: Vec<&str> = payload.split('|').collect();
    if parts.len() != 4 || parts[0] != "v1" {
        anyhow::bail!("invalid scheduled event cursor format: expected v1 format");
    }
    let guild_id = parts[1].trim().to_string();
    if guild_id.is_empty() {
        anyhow::bail!("scheduled event cursor missing guild_id");
    }
    let start_time = Timestamp::parse_rfc3339(parts[2].trim())
        .map_err(|e| anyhow::anyhow!("Failed to parse cursor timestamp: {e}"))?;
    let id = Uuid::parse_str(parts[3].trim())
        .map_err(|e| anyhow::anyhow!("Failed to parse cursor UUID: {e}"))?;

    Ok(ScheduledEventCursor {
        guild_id,
        start_time,
        id,
    })
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct EconomyPurchaseRequestRecord {
    pub guild_id: String,
    pub interaction_id: String,
    pub user_id: String,
    pub item_id: Uuid,
    pub purchase_id: Uuid,
    pub balance_after: i64,
    pub created_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EconomyIdempotencyEntry {
    pub user_id: String,
    pub created_at: Timestamp,
    pub outcome_json: String,
}

pub fn validate_snowflake(label: &str, id: &str) -> anyhow::Result<u64> {
    anyhow::ensure!(!id.is_empty(), "{label} cannot be empty");
    anyhow::ensure!(
        id.chars().all(|c| c.is_ascii_digit()),
        "{label} must contain only decimal digits"
    );
    let parsed = id
        .parse::<u64>()
        .map_err(|_| anyhow::anyhow!("{label} must be a valid decimal Discord snowflake"))?;
    anyhow::ensure!(parsed != 0, "{label} must be nonzero");
    Ok(parsed)
}

enum DutySettingsWrite {
    Upsert,
    Replace(Option<i64>),
}

const INITIAL_POLICY_REVISION: i64 = 1;
const DUTY_ROLE_REVOCATION_LEASE_SECONDS: i64 = 300;
const DUTY_ROLE_GRANT_LEASE_SECONDS: i64 = 60;

fn validate_duty_settings(settings: &ModeratorDutySettings) -> anyhow::Result<()> {
    validate_snowflake("guild_id", &settings.guild_id)?;
    for (label, id) in [
        ("staff_role_id", &settings.staff_role_id),
        ("on_call_role_id", &settings.on_call_role_id),
        ("fallback_channel_id", &settings.fallback_channel_id),
        (
            "role_authorized_by_user_id",
            &settings.role_authorized_by_user_id,
        ),
    ] {
        if let Some(id) = id {
            validate_snowflake(label, id)?;
        }
    }
    Ok(())
}

fn duty_policy_role<'a>(
    settings: &'a ModeratorDutySettings,
    profile: &ModeratorDutyProfile,
) -> anyhow::Result<&'a str> {
    anyhow::ensure!(settings.guild_id == profile.guild_id, "Duty guild mismatch");
    let role_id = settings
        .on_call_role_id
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("Duty policy has no on-call role"))?;
    validate_snowflake("guild_id", &settings.guild_id)?;
    validate_snowflake("user_id", &profile.user_id)?;
    validate_snowflake("role_id", role_id)?;
    Ok(role_id)
}

pub fn validate_birthday_date(month: i16, day: i16) -> anyhow::Result<()> {
    if !(1..=12).contains(&month) {
        anyhow::bail!("Miesiąc musi być z zakresu od 1 do 12");
    }
    let max_days = match month {
        2 => 29, // Allow Feb 29 for leap year births
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    if !(1..=max_days).contains(&day) {
        anyhow::bail!("Nieprawidłowy dzień dla wybranego miesiąca (max {max_days})");
    }
    Ok(())
}

pub const MIN_POLL_QUESTION_CHARS: usize = 1;
pub const MAX_POLL_QUESTION_CHARS: usize = 300;
pub const MIN_POLL_OPTIONS: usize = 2;
pub const MAX_POLL_OPTIONS: usize = 10;
pub const MIN_POLL_OPTION_CHARS: usize = 1;
pub const MAX_POLL_OPTION_CHARS: usize = 55;

pub fn validate_poll_input(question: &str, options: &[String]) -> anyhow::Result<()> {
    let q_trimmed = question.trim();
    let q_len = q_trimmed.chars().count();
    anyhow::ensure!(
        (MIN_POLL_QUESTION_CHARS..=MAX_POLL_QUESTION_CHARS).contains(&q_len),
        "question must contain {MIN_POLL_QUESTION_CHARS}..={MAX_POLL_QUESTION_CHARS} characters"
    );

    anyhow::ensure!(
        (MIN_POLL_OPTIONS..=MAX_POLL_OPTIONS).contains(&options.len()),
        "options must contain {MIN_POLL_OPTIONS}..={MAX_POLL_OPTIONS} answers"
    );

    let mut seen = std::collections::HashSet::with_capacity(options.len());
    for option in options {
        let opt_trimmed = option.trim();
        let opt_len = opt_trimmed.chars().count();
        anyhow::ensure!(
            (MIN_POLL_OPTION_CHARS..=MAX_POLL_OPTION_CHARS).contains(&opt_len),
            "option must contain {MIN_POLL_OPTION_CHARS}..={MAX_POLL_OPTION_CHARS} characters"
        );
        anyhow::ensure!(
            seen.insert(opt_trimmed.to_lowercase()),
            "duplicate poll option: '{opt_trimmed}'"
        );
    }

    Ok(())
}

/// Computes the exact next occurrence date of a birthday on or after `today`.
///
/// For Feb 29 birthdays, this calculates the next actual leap day (Feb 29) on or after `today`,
/// searching up to 8 years ahead (which handles the century non-leap gap, e.g. year 2100).
#[must_use]
pub fn next_birthday_date(month: i16, day: i16, today: Date) -> Option<Date> {
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let current_year = today.year();
    (current_year..=current_year + 8).find_map(|year| {
        let candidate = Date::new(year, month as i8, day as i8).ok()?;
        if candidate >= today {
            Some(candidate)
        } else {
            None
        }
    })
}

pub fn snowflake_created_at(id: u64) -> Timestamp {
    let millis = (id >> 22) + 1_420_070_400_000;
    Timestamp::from_millisecond(millis as i64).unwrap_or_else(|_| Timestamp::now())
}

/// Background janitor periodically pruning expired identity history records.
pub async fn run_identity_history_janitor(
    storage: Storage,
    mut shutdown_rx: tokio::sync::broadcast::Receiver<()>,
    interval: std::time::Duration,
) {
    let mut timer = tokio::time::interval(interval);
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    tracing::info!(
        interval_secs = interval.as_secs(),
        "started member identity history janitor"
    );

    loop {
        tokio::select! {
            _ = shutdown_rx.recv() => {
                tracing::info!("member identity history janitor received shutdown signal");
                break;
            }
            _ = timer.tick() => {
                match storage.cleanup_expired_identity_history().await {
                    Ok(count) => {
                        if count > 0 {
                            tracing::info!(count, "expired member identity history records pruned");
                        } else {
                            tracing::debug!("expired member identity history check completed (0 pruned)");
                        }
                    }
                    Err(error) => {
                        tracing::warn!(?error, "failed to cleanup expired member identity history records");
                    }
                }
            }
        }
    }
}

/// Background janitor periodically pruning expired economy idempotency and purchase request records.
pub async fn run_economy_idempotency_janitor(
    storage: Storage,
    metrics: Option<std::sync::Arc<crate::metrics::Metrics>>,
    mut shutdown_rx: tokio::sync::broadcast::Receiver<()>,
    interval: std::time::Duration,
    retention: SignedDuration,
) {
    let mut timer = tokio::time::interval(interval);
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    tracing::info!(
        interval_secs = interval.as_secs(),
        retention_hours = retention.as_hours(),
        "started economy idempotency janitor"
    );

    loop {
        tokio::select! {
            _ = shutdown_rx.recv() => {
                tracing::info!("economy idempotency janitor received shutdown signal");
                break;
            }
            _ = timer.tick() => {
                let cutoff = Timestamp::now() - retention;
                let pruned_purchases = match storage.prune_economy_purchase_requests(cutoff, 1000).await {
                    Ok(n) => n,
                    Err(err) => {
                        tracing::warn!(?err, "failed to prune expired economy purchase requests");
                        0
                    }
                };
                let pruned_idem = match storage.prune_economy_idempotency(cutoff, 1000).await {
                    Ok(n) => n,
                    Err(err) => {
                        tracing::warn!(?err, "failed to prune expired economy idempotency entries");
                        0
                    }
                };
                let total = pruned_purchases + pruned_idem;
                if total > 0 {
                    if let Some(m) = &metrics {
                        m.economy_idempotency_pruned_total.fetch_add(total, std::sync::atomic::Ordering::Relaxed);
                    }
                    tracing::info!(
                        pruned_purchases,
                        pruned_idem,
                        "pruned expired economy idempotency records"
                    );
                } else {
                    tracing::debug!("economy idempotency janitor check completed (0 pruned)");
                }
            }
        }
    }
}

/// Background janitor periodically pruning expired AI metering idempotency events (#314).
pub async fn run_ai_metering_idempotency_janitor(
    storage: Storage,
    metrics: Option<std::sync::Arc<crate::metrics::Metrics>>,
    mut shutdown_rx: tokio::sync::broadcast::Receiver<()>,
    interval: std::time::Duration,
    retention: SignedDuration,
) {
    let mut timer = tokio::time::interval(interval);
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    tracing::info!(
        interval_secs = interval.as_secs(),
        retention_days = retention.as_hours() / 24,
        "started AI metering idempotency janitor"
    );

    loop {
        tokio::select! {
            _ = shutdown_rx.recv() => {
                tracing::info!("AI metering idempotency janitor received shutdown signal");
                break;
            }
            _ = timer.tick() => {
                let cutoff = Timestamp::now() - retention;
                let pruned = match storage.prune_ai_metering_events(cutoff, 1000).await {
                    Ok(n) => n,
                    Err(err) => {
                        tracing::warn!(?err, "failed to prune expired AI metering events");
                        0
                    }
                };
                if pruned > 0 {
                    if let Some(m) = &metrics {
                        m.ai_metering_pruned_total.fetch_add(pruned, std::sync::atomic::Ordering::Relaxed);
                    }
                    tracing::info!(
                        pruned,
                        "pruned expired AI metering events"
                    );
                } else {
                    tracing::debug!("AI metering idempotency janitor check completed (0 pruned)");
                }
            }
        }
    }
}

/// Background janitor periodically pruning expired integration dedupe records and delivery logs (#346).
pub async fn run_integrations_retention_janitor(
    storage: Storage,
    mut shutdown_rx: tokio::sync::broadcast::Receiver<()>,
    interval: std::time::Duration,
    dedupe_retention: SignedDuration,
    logs_retention: SignedDuration,
) {
    let mut timer = tokio::time::interval(interval);
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    tracing::info!(
        interval_secs = interval.as_secs(),
        dedupe_retention_days = dedupe_retention.as_hours() / 24,
        logs_retention_days = logs_retention.as_hours() / 24,
        "started integrations retention janitor"
    );

    loop {
        tokio::select! {
            _ = shutdown_rx.recv() => {
                tracing::info!("integrations retention janitor received shutdown signal");
                break;
            }
            _ = timer.tick() => {
                let now = Timestamp::now();
                let dedupe_cutoff = now - dedupe_retention;
                let logs_cutoff = now - logs_retention;

                match storage.prune_event_dedupes(dedupe_cutoff, 1000).await {
                    Ok(n) if n > 0 => {
                        tracing::info!(pruned = n, "pruned expired integration event dedupe records");
                    }
                    Ok(_) => {}
                    Err(err) => {
                        tracing::warn!(?err, "failed to prune expired integration event dedupe records");
                    }
                }

                match storage.prune_delivery_logs(logs_cutoff, 1000).await {
                    Ok(n) if n > 0 => {
                        tracing::info!(pruned = n, "pruned expired integration delivery logs");
                    }
                    Ok(_) => {}
                    Err(err) => {
                        tracing::warn!(?err, "failed to prune expired integration delivery logs");
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct MemberIdentityRecord {
    pub id: Uuid,
    pub guild_id: String,
    pub user_id: String,
    pub kind: String,
    pub old_value: Option<String>,
    pub new_value: Option<String>,
    pub observed_at: Timestamp,
    pub expires_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct MemberSnapshot {
    pub guild_id: String,
    pub user_id: String,
    pub username: String,
    pub global_name: Option<String>,
    pub nickname: Option<String>,
    pub role_ids: serde_json::Value,
    pub joined_at: Option<Timestamp>,
    pub account_created_at: Option<Timestamp>,
    pub updated_at: Timestamp,
}

#[derive(Clone, Debug)]
pub struct UpsertMemberSnapshotParams<'a> {
    pub guild_id: &'a str,
    pub user_id: &'a str,
    pub username: &'a str,
    pub global_name: Option<&'a str>,
    pub nickname: Option<&'a str>,
    pub role_ids: &'a [String],
    pub joined_at: Option<Timestamp>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MemberSearchFilter {
    #[serde(default)]
    pub role_ids: Vec<String>,
    #[serde(default)]
    pub exclude_role_ids: Vec<String>,
    pub joined_after: Option<Timestamp>,
    pub joined_before: Option<Timestamp>,
    pub account_created_after: Option<Timestamp>,
    pub account_created_before: Option<Timestamp>,
    pub min_case_count: Option<i64>,
    pub identity_changed_after: Option<Timestamp>,
    pub limit: Option<u16>,
    pub cursor: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MemberSearchRow {
    pub user_id: String,
    pub username: String,
    pub global_name: Option<String>,
    pub nickname: Option<String>,
    pub role_ids: Vec<String>,
    pub joined_at: Option<Timestamp>,
    pub account_created_at: Option<Timestamp>,
    pub moderation_case_count: i64,
    pub xp: Option<i64>,
    pub level: Option<i32>,
    pub message_count: Option<i64>,
    pub recent_name_changes: i64,
}

/// Encodes a pagination cursor as "{timestamp_millis}_{user_id}" or "null_{user_id}".
pub fn encode_member_search_cursor(joined_at: Option<Timestamp>, user_id: &str) -> String {
    match joined_at {
        Some(dt) => format!("{}_{}", dt.as_millisecond(), user_id),
        None => format!("null_{}", user_id),
    }
}

/// Parses a pagination cursor into (joined_at, user_id).
/// Supports both composite keyset ("{millis}_{user_id}" or "null_{user_id}") and legacy plain user_id.
pub fn parse_member_search_cursor(cursor: &str) -> Option<(Option<Timestamp>, String)> {
    let trimmed = cursor.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Some((left, right)) = trimmed.split_once('_') {
        let user_id = right.trim().to_string();
        if user_id.is_empty() || !user_id.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        if left.eq_ignore_ascii_case("null") || left.eq_ignore_ascii_case("none") {
            return Some((None, user_id));
        }
        if let Ok(ms) = left.parse::<i64>() {
            return Timestamp::from_millisecond(ms)
                .ok()
                .map(|dt| (Some(dt), user_id));
        }
    }

    if trimmed.chars().all(|c| c.is_ascii_digit()) {
        return Some((None, trimmed.to_string()));
    }

    None
}

/// Returns true if (row_joined_at, row_user_id) comes strictly after (cursor_joined_at, cursor_user_id)
/// according to ORDER BY joined_at DESC NULLS LAST, user_id ASC.
pub fn is_member_after_cursor(
    row_joined_at: Option<Timestamp>,
    row_user_id: &str,
    cursor_joined_at: Option<Timestamp>,
    cursor_user_id: &str,
) -> bool {
    match cursor_joined_at {
        Some(cur_dt) => match row_joined_at {
            Some(row_dt) => row_dt < cur_dt || (row_dt == cur_dt && row_user_id > cursor_user_id),
            None => true,
        },
        None => row_joined_at.is_none() && row_user_id > cursor_user_id,
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CleanupFilter {
    pub author_id: Option<String>,
    #[serde(default)]
    pub bots_only: bool,
    #[serde(default)]
    pub humans_only: bool,
    pub contains: Option<String>,
    pub has_link: Option<bool>,
    pub has_attachment: Option<bool>,
    #[serde(default)]
    pub duplicate_only: bool,
    #[serde(default)]
    pub include_pinned: bool,
    pub before_message_id: Option<String>,
    pub after_message_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct CleanupPlan {
    pub id: Uuid,
    pub guild_id: String,
    pub channel_id: String,
    pub actor_user_id: String,
    pub message_ids: Value,
    pub created_at: Timestamp,
    pub expires_at: Timestamp,
    pub consumed_at: Option<Timestamp>,
}

impl CleanupPlan {
    pub fn message_ids_vec(&self) -> Vec<String> {
        serde_json::from_value(self.message_ids.clone()).unwrap_or_default()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct CompanionChannelMapping {
    pub id: Uuid,
    pub guild_id: String,
    pub voice_channel_id: String,
    pub text_channel_id: String,
    pub allow_send_messages: bool,
    pub allow_read_history: bool,
    pub created_at: Timestamp,
    #[serde(default = "default_true_field")]
    pub enabled: bool,
}

pub const MAX_COMPANION_MAPPINGS_PER_GUILD: usize = 50;
pub const MAX_AI_DOCUMENTS_PER_GUILD: usize = 200;
pub const MAX_AI_DOCUMENTS_BYTES_PER_GUILD: usize = 8 * 1024 * 1024;
pub const MAX_QUOTES_PER_GUILD: usize = 5_000;
pub const MAX_QUOTES_PER_AUTHOR_PER_GUILD: usize = 250;
pub const MAX_QUOTES_PER_USER_PER_GUILD: usize = MAX_QUOTES_PER_AUTHOR_PER_GUILD;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CompanionMappingItem {
    pub voice_channel_id: String,
    pub text_channel_id: String,
    #[serde(default = "default_true_field")]
    pub allow_send_messages: bool,
    #[serde(default = "default_true_field")]
    pub allow_read_history: bool,
    #[serde(default = "default_true_field")]
    pub enabled: bool,
}

impl CompanionMappingItem {
    pub fn new(
        voice_channel_id: impl Into<String>,
        text_channel_id: impl Into<String>,
        allow_send_messages: bool,
        allow_read_history: bool,
    ) -> Self {
        Self {
            voice_channel_id: voice_channel_id.into(),
            text_channel_id: text_channel_id.into(),
            allow_send_messages,
            allow_read_history,
            enabled: true,
        }
    }

    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

fn default_true_field() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct CompanionChannelLease {
    pub guild_id: String,
    pub voice_channel_id: String,
    pub text_channel_id: String,
    pub user_id: String,
    pub granted_at: Timestamp,
    pub generation: Uuid,
    #[serde(default = "default_lease_status")]
    pub status: String,
    #[serde(default)]
    pub revoke_attempts: i32,
    pub next_attempt_at: Option<Timestamp>,
    pub last_error: Option<String>,
    pub revoked_at: Option<Timestamp>,
    #[serde(default)]
    pub allow_bits: i64,
    #[serde(default)]
    pub deny_bits: i64,
}

fn default_lease_status() -> String {
    "active".to_string()
}

#[derive(Clone, Copy, Debug)]
pub struct RecordCompanionLeaseParams<'a> {
    pub guild_id: &'a str,
    pub voice_channel_id: &'a str,
    pub text_channel_id: &'a str,
    pub user_id: &'a str,
    pub generation: Uuid,
    pub allow_bits: i64,
    pub deny_bits: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct ProgressionSeason {
    pub id: Uuid,

    pub guild_id: String,

    pub season_number: i32,

    pub name: String,

    pub standings_json: Value,

    pub archived_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct ScheduledEvent {
    pub id: Uuid,

    pub guild_id: String,

    pub title: String,

    pub description: String,

    pub start_time: Timestamp,

    pub end_time: Option<Timestamp>,

    pub timezone: String,

    pub max_participants: Option<i32>,

    pub created_at: Timestamp,
}

impl ScheduledEvent {
    pub fn registration_deadline(&self) -> Timestamp {
        self.end_time.unwrap_or_else(|| {
            self.start_time
                .saturating_add(SignedDuration::from_hours(1))
        })
    }

    pub fn is_registration_open(&self, now: Timestamp) -> bool {
        now < self.registration_deadline()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct EventRoster {
    pub event_id: Uuid,

    pub user_id: String,

    pub role_type: String,

    pub position: i32,

    pub joined_at: Timestamp,
}

pub const EVENT_VOICE_MODE_NOTIFY_ONLY: &str = "notify_only";
pub const EVENT_VOICE_MODE_AUTO_MOVE: &str = "auto_move";

pub const EVENT_VOICE_READY_STATUS_WAITING: &str = "waiting";
pub const EVENT_VOICE_READY_STATUS_READY: &str = "ready";
pub const EVENT_VOICE_READY_STATUS_EXPIRED: &str = "expired";

pub const EVENT_VOICE_JOB_KIND_NOTIFY_READY: &str = "notify_ready";
pub const EVENT_VOICE_JOB_KIND_MOVE_VOICE: &str = "move_voice";

pub const EVENT_VOICE_JOB_STATE_PENDING: &str = "pending";
pub const EVENT_VOICE_JOB_STATE_LEASED: &str = "leased";
pub const EVENT_VOICE_JOB_STATE_DONE: &str = "done";
pub const EVENT_VOICE_JOB_STATE_FAILED: &str = "failed";
pub const EVENT_VOICE_JOB_STATE_CANCELED: &str = "canceled";

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct EventVoiceQueueConfig {
    pub event_id: Uuid,
    pub guild_id: String,
    pub enabled: bool,
    pub lobby_channel_id: Option<String>,
    pub target_channel_id: Option<String>,
    pub mode: String,
    pub updated_at: Timestamp,
}

impl Default for EventVoiceQueueConfig {
    fn default() -> Self {
        Self {
            event_id: Uuid::nil(),
            guild_id: String::new(),
            enabled: false,
            lobby_channel_id: None,
            target_channel_id: None,
            mode: EVENT_VOICE_MODE_NOTIFY_ONLY.to_string(),
            updated_at: Timestamp::now(),
        }
    }
}

pub fn validate_event_voice_queue_config(config: &EventVoiceQueueConfig) -> anyhow::Result<()> {
    if config.mode != EVENT_VOICE_MODE_NOTIFY_ONLY && config.mode != EVENT_VOICE_MODE_AUTO_MOVE {
        anyhow::bail!(
            "Invalid voice queue mode: {}. Allowed: 'notify_only', 'auto_move'",
            config.mode
        );
    }
    if config.enabled {
        let lobby = config.lobby_channel_id.as_deref().unwrap_or("").trim();
        let target = config.target_channel_id.as_deref().unwrap_or("").trim();
        if lobby.is_empty() {
            anyhow::bail!("lobby_channel_id is required when voice queue is enabled");
        }
        if target.is_empty() {
            anyhow::bail!("target_channel_id is required when voice queue is enabled");
        }
        validate_snowflake("lobby_channel_id", lobby)?;
        validate_snowflake("target_channel_id", target)?;
        if lobby == target {
            anyhow::bail!(
                "lobby_channel_id and target_channel_id must be different voice channels"
            );
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct EventVoiceMemberState {
    pub event_id: Uuid,
    pub guild_id: String,
    pub user_id: String,
    pub ready_status: String,
    pub consent_auto_move: bool,
    pub generation: i64,
    pub ready_at: Option<Timestamp>,
    pub updated_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EventVoiceQueueRosterEntry {
    pub event_id: Uuid,
    pub user_id: String,
    pub role_type: String,
    pub position: i32,
    pub joined_at: Timestamp,
    pub ready_status: String,
    pub consent_auto_move: bool,
    pub generation: i64,
    pub ready_at: Option<Timestamp>,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct EventVoiceOutboxJob {
    pub id: Uuid,
    pub event_id: Uuid,
    pub guild_id: String,
    pub user_id: String,
    pub kind: String,
    pub state: String,
    pub attempts: i32,
    pub next_attempt_at: Timestamp,
    pub lease_owner: Option<String>,
    pub lease_until: Option<Timestamp>,
    pub generation: i64,
    pub last_error: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct Tournament {
    pub id: Uuid,

    pub guild_id: String,

    pub name: String,

    pub bracket_json: Value,

    pub status: String,

    pub created_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct InviteTracking {
    pub guild_id: String,

    pub code: String,

    pub inviter_id: String,

    pub uses: i32,

    pub campaign_tag: Option<String>,

    pub created_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct DynamicVoiceRoom {
    pub channel_id: String,

    pub guild_id: String,

    pub owner_id: String,

    pub empty_since: Option<Timestamp>,

    pub created_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct FeedSubscription {
    pub id: Uuid,

    pub guild_id: String,

    pub channel_id: String,

    pub feed_type: String,

    pub url_or_target: String,

    pub watermark: Option<String>,

    pub last_polled_at: Option<Timestamp>,

    pub created_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct GameAccountLink {
    pub id: Uuid,

    pub guild_id: String,

    pub user_id: String,

    pub platform: String,

    pub platform_account_id: String,

    pub verification_code: Option<String>,

    pub verified: bool,

    pub created_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct CountingGame {
    pub guild_id: String,

    pub channel_id: String,

    pub current_count: i64,

    pub last_user_id: Option<String>,

    pub highest_count: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct CardCollection {
    pub id: Uuid,

    pub guild_id: String,

    pub user_id: String,

    pub card_id: String,

    pub card_name: String,

    pub rarity: String,

    pub acquired_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct CardTrade {
    pub id: Uuid,

    pub guild_id: String,

    pub initiator_user_id: String,

    pub initiator_card_id: Uuid,

    pub target_user_id: String,

    pub target_card_id: Uuid,

    pub status: String,

    pub created_at: Timestamp,

    pub updated_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct TupperProfile {
    pub id: Uuid,

    pub guild_id: String,

    pub user_id: String,

    pub name: String,

    pub avatar_url: Option<String>,

    pub prefix_or_brackets: String,

    pub created_at: Timestamp,
}

#[derive(thiserror::Error, Debug)]
pub enum TupperError {
    #[error("Tupper prefix already exists for this user")]
    PrefixConflict,
    #[error(transparent)]
    Database(#[from] sqlx::Error),
    #[error(transparent)]
    Other(#[from] anyhow::Error),
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct FaqEntry {
    pub id: Uuid,

    pub guild_id: String,

    pub question: String,

    pub answer: String,

    pub aliases_json: Value,

    pub category: String,

    pub created_at: Timestamp,

    pub updated_at: Timestamp,
}

// ==========================================

// Phase 4: Integrations & Extensibility (#92-#107)

// ==========================================

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct IntegrationConnection {
    pub id: Uuid,

    pub guild_id: String,

    pub provider: String,

    pub provider_account_id: Option<String>,

    pub access_token: Option<String>,

    pub refresh_token: Option<String>,

    pub token_expires_at: Option<Timestamp>,

    pub scopes: Value,

    pub metadata: Value,

    pub enabled: bool,

    pub created_at: Timestamp,

    pub updated_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct IntegrationWebhookSubscription {
    pub id: Uuid,

    pub guild_id: String,

    pub provider: String,

    pub external_id: String,

    pub secret_token: Option<String>,

    pub target_channel_id: String,

    pub config: Value,

    pub active: bool,

    pub created_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct IntegrationDeliveryLog {
    pub id: Uuid,

    pub guild_id: String,

    pub provider: String,

    pub event_type: String,

    pub status: String,

    pub error_message: Option<String>,

    pub payload_summary: Value,

    pub created_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct LinkedAccount {
    pub id: Uuid,

    pub guild_id: String,

    pub discord_user_id: String,

    pub provider: String,

    pub provider_subject: String,

    pub attributes: Value,

    pub verified_at: Timestamp,

    pub synced_role_id: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum LinkedAccountConflict {
    #[error("That account is already linked to another member.")]
    SubjectInUse,
    #[error("A verified profile is already linked for this provider.")]
    Protected,
}

impl LinkedAccount {
    pub(crate) fn is_self_reported(&self) -> bool {
        self.synced_role_id.is_none()
            && self.attributes.get("self_reported") == Some(&Value::Bool(true))
            && self.attributes.get("verified") != Some(&Value::Bool(true))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct SteamLfgPost {
    pub id: Uuid,

    pub guild_id: String,

    pub author_id: String,

    pub game_id: String,

    pub game_name: String,

    pub description: String,

    pub max_players: i32,

    pub current_players: Value,

    pub expires_at: Timestamp,

    pub created_at: Timestamp,
}

pub const MAX_STEAM_LFG_GAME_ID_CHARS: usize = 64;
pub const MAX_STEAM_LFG_GAME_ID_BYTES: usize = MAX_STEAM_LFG_GAME_ID_CHARS * 4;
pub const MAX_STEAM_LFG_GAME_NAME_CHARS: usize = 120;
pub const MAX_STEAM_LFG_GAME_NAME_BYTES: usize = MAX_STEAM_LFG_GAME_NAME_CHARS * 4;
pub const MAX_STEAM_LFG_DESCRIPTION_CHARS: usize = 1_000;
pub const MAX_STEAM_LFG_DESCRIPTION_BYTES: usize = MAX_STEAM_LFG_DESCRIPTION_CHARS * 4;
/// Maximum combined UTF-8 byte budget of user-supplied text fields (`game_id` + `game_name` + `description`)
/// stored in a single `SteamLfgPost` record (256 + 480 + 4,000 = 4,736 bytes).
pub const MAX_STEAM_LFG_TEXT_PAYLOAD_BYTES: usize =
    MAX_STEAM_LFG_GAME_ID_BYTES + MAX_STEAM_LFG_GAME_NAME_BYTES + MAX_STEAM_LFG_DESCRIPTION_BYTES;

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum SteamLfgValidationError {
    #[error("{0}")]
    InvalidInput(String),
}

/// Unvalidated Steam LFG text payload before trimming, character/byte bounds checks,
/// and control-character sanitization.
#[derive(Debug, Clone)]
pub struct SteamLfgInput<'a> {
    pub game_id: &'a str,
    pub game_name: &'a str,
    pub description: &'a str,
}

/// Validated and trimmed Steam LFG text fields guaranteed to stay within `MAX_STEAM_LFG_TEXT_PAYLOAD_BYTES`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormalizedSteamLfgInput {
    pub game_id: String,
    pub game_name: String,
    pub description: String,
}

fn normalize_steam_lfg_text(
    input: &str,
    field: &str,
    min_chars: usize,
    max_chars: usize,
    max_bytes: usize,
    allow_newlines_and_tabs: bool,
) -> Result<String, SteamLfgValidationError> {
    let trimmed = input.trim();
    let trimmed_bytes = trimmed.len();
    if trimmed_bytes == 0 && min_chars > 0 {
        return Err(SteamLfgValidationError::InvalidInput(format!(
            "{field} cannot be empty or whitespace only"
        )));
    }
    if trimmed_bytes > max_bytes {
        return Err(SteamLfgValidationError::InvalidInput(format!(
            "{field} exceeds maximum size of {max_bytes} bytes ({max_chars} characters)"
        )));
    }
    let char_count = trimmed.chars().count();
    if char_count < min_chars || char_count > max_chars {
        return Err(SteamLfgValidationError::InvalidInput(format!(
            "{field} must contain {min_chars}..={max_chars} characters"
        )));
    }
    if input
        .chars()
        .any(|c| c.is_control() && !(allow_newlines_and_tabs && matches!(c, '\n' | '\r' | '\t')))
    {
        return Err(SteamLfgValidationError::InvalidInput(format!(
            "{field} contains forbidden control characters"
        )));
    }
    Ok(trimmed.to_owned())
}

/// Validates and normalizes a Steam LFG `game_id` identifier.
///
/// Accepts Steam AppIDs (e.g. `"730"`) as well as non-Steam game slugs/identifiers (e.g. `"poe2"`,
/// `"game_0"`), enforcing 1..=64 Unicode characters (max 256 UTF-8 bytes) with no control characters
/// or internal whitespace after trimming.
pub fn validate_steam_lfg_game_id(input: &str) -> Result<String, SteamLfgValidationError> {
    let normalized = normalize_steam_lfg_text(
        input,
        "game_id",
        1,
        MAX_STEAM_LFG_GAME_ID_CHARS,
        MAX_STEAM_LFG_GAME_ID_BYTES,
        false,
    )?;
    if normalized.chars().any(char::is_whitespace) {
        return Err(SteamLfgValidationError::InvalidInput(
            "game_id cannot contain internal whitespace".to_string(),
        ));
    }
    Ok(normalized)
}

impl<'a> SteamLfgInput<'a> {
    /// Validates and normalizes `game_id`, `game_name`, and `description`.
    pub fn validate_normalize(&self) -> Result<NormalizedSteamLfgInput, SteamLfgValidationError> {
        let game_id = validate_steam_lfg_game_id(self.game_id)?;
        let game_name = normalize_steam_lfg_text(
            self.game_name,
            "game_name",
            1,
            MAX_STEAM_LFG_GAME_NAME_CHARS,
            MAX_STEAM_LFG_GAME_NAME_BYTES,
            false,
        )?;
        let description = normalize_steam_lfg_text(
            self.description,
            "description",
            0,
            MAX_STEAM_LFG_DESCRIPTION_CHARS,
            MAX_STEAM_LFG_DESCRIPTION_BYTES,
            true,
        )?;
        Ok(NormalizedSteamLfgInput {
            game_id,
            game_name,
            description,
        })
    }
}

/// Validates and normalizes a [`SteamLfgPost`] prior to storage persistence so callers outside
/// the HTTP layer cannot bypass field length or control-character bounds.
pub fn normalize_steam_lfg_post(
    mut post: SteamLfgPost,
) -> Result<SteamLfgPost, SteamLfgValidationError> {
    let normalized = SteamLfgInput {
        game_id: &post.game_id,
        game_name: &post.game_name,
        description: &post.description,
    }
    .validate_normalize()?;
    post.game_id = normalized.game_id;
    post.game_name = normalized.game_name;
    post.description = normalized.description;
    Ok(post)
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct GitHubDevopsMapping {
    pub id: Uuid,

    pub guild_id: String,

    pub repo_full_name: String,

    pub thread_channel_id: String,

    pub issue_or_pr_number: i32,

    pub discord_thread_id: String,

    pub last_status: String,

    pub created_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct TwitchStreamSubscription {
    pub id: Uuid,

    pub guild_id: String,

    pub streamer_login: String,

    pub streamer_id: String,

    pub discord_channel_id: String,

    pub live_role_id: Option<String>,

    pub last_message_id: Option<String>,

    pub is_live: bool,

    pub last_title: Option<String>,

    pub last_game: Option<String>,

    pub created_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct KickStreamSubscription {
    pub id: Uuid,

    pub guild_id: String,

    pub slug: String,

    pub channel_id: String,

    pub discord_channel_id: String,

    pub live_role_id: Option<String>,

    pub last_message_id: Option<String>,

    pub is_live: bool,

    pub created_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct YouTubeChannelSubscription {
    pub id: Uuid,

    pub guild_id: String,

    pub channel_id: String,

    pub channel_title: String,

    pub discord_channel_id: String,

    pub last_video_id: Option<String>,

    pub created_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct TelegramBridge {
    pub id: Uuid,

    pub guild_id: String,

    pub telegram_chat_id: String,

    pub discord_channel_id: String,

    pub secret_token: String,

    pub paused: bool,

    pub created_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct TelegramMessageMapping {
    pub id: Uuid,

    pub bridge_id: Uuid,

    pub telegram_message_id: String,

    pub discord_message_id: String,

    pub direction: String,

    pub created_at: Timestamp,
}

pub const MAX_WORKFLOWS_PER_GUILD: usize = 200;
pub const MAX_WORKFLOW_TOTAL_BYTES_PER_GUILD: usize = 8 * 1024 * 1024; // 8 MiB
pub const MAX_WORKFLOW_NAME_CHARS: usize = 120;
pub const MAX_WORKFLOW_NAME_BYTES: usize = 480;
pub const MAX_WORKFLOW_NODE_ID_CHARS: usize = 64;
pub const MAX_WORKFLOW_NODE_CONFIG_BYTES: usize = 8 * 1024; // 8 KiB
pub const MAX_WORKFLOW_DEFINITION_BYTES: usize = 64 * 1024; // 64 KiB
pub const DEFAULT_WORKFLOWS_PAGE_LIMIT: usize = 25;
pub const MAX_WORKFLOWS_PAGE_LIMIT: usize = 100;

#[derive(Debug, thiserror::Error)]
pub enum WorkflowStorageError {
    #[error("Workflow quota exceeded for guild: {0}")]
    QuotaExceeded(String),
    #[error("Workflow definition not found: {0}")]
    NotFound(Uuid),
    #[error("Invalid workflow content: {0}")]
    Validation(String),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorkflowDefinitionsPage {
    pub items: Vec<WorkflowDefinition>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowDefinitionCursor {
    pub guild_id: String,
    pub created_at: Timestamp,
    pub id: Uuid,
}

pub fn encode_workflow_definition_cursor(
    guild_id: &str,
    created_at: &Timestamp,
    id: &Uuid,
) -> String {
    let payload = format!("v1|{}|{}|{}", guild_id.trim(), created_at.to_rfc3339(), id);
    base64url_encode_store_cursor(payload.as_bytes())
}

pub fn decode_workflow_definition_cursor(cursor: &str) -> anyhow::Result<WorkflowDefinitionCursor> {
    let trimmed = cursor.trim();
    if trimmed.is_empty() {
        anyhow::bail!("empty cursor");
    }

    let decoded = base64url_decode_store_cursor(trimmed).map_err(|e| {
        anyhow::anyhow!("invalid base64url encoding for workflow definition cursor: {e}")
    })?;
    let payload = String::from_utf8(decoded)
        .map_err(|e| anyhow::anyhow!("cursor is not valid UTF-8: {e}"))?;
    let parts: Vec<&str> = payload.split('|').collect();
    if parts.len() != 4 || parts[0] != "v1" {
        anyhow::bail!("invalid workflow definition cursor format: expected v1 format");
    }
    let guild_id = parts[1].trim().to_string();
    if guild_id.is_empty() {
        anyhow::bail!("workflow definition cursor missing guild_id");
    }
    let created_at = Timestamp::parse_rfc3339(parts[2].trim())
        .map_err(|e| anyhow::anyhow!("Failed to parse cursor timestamp: {e}"))?;
    let id = Uuid::parse_str(parts[3].trim())
        .map_err(|e| anyhow::anyhow!("Failed to parse cursor UUID: {e}"))?;

    Ok(WorkflowDefinitionCursor {
        guild_id,
        created_at,
        id,
    })
}

pub fn validate_workflow_definition_content(
    name: &str,
    dag_nodes: &Value,
    dag_edges: &Value,
) -> anyhow::Result<(String, usize)> {
    let trimmed_name = name.trim();
    if trimmed_name.is_empty() {
        anyhow::bail!(WorkflowStorageError::Validation(
            "Workflow name cannot be empty".to_string()
        ));
    }
    if trimmed_name.chars().count() > MAX_WORKFLOW_NAME_CHARS {
        anyhow::bail!(WorkflowStorageError::Validation(format!(
            "Workflow name exceeds maximum length of {} characters",
            MAX_WORKFLOW_NAME_CHARS
        )));
    }
    if trimmed_name.len() > MAX_WORKFLOW_NAME_BYTES {
        anyhow::bail!(WorkflowStorageError::Validation(format!(
            "Workflow name exceeds maximum limit of {} bytes",
            MAX_WORKFLOW_NAME_BYTES
        )));
    }

    let nodes: Vec<crate::integrations::providers::workflow::WorkflowNode> =
        serde_json::from_value(dag_nodes.clone())
            .map_err(|e| WorkflowStorageError::Validation(format!("Invalid dag_nodes: {e}")))?;
    let edges: Vec<crate::integrations::providers::workflow::WorkflowEdge> =
        serde_json::from_value(dag_edges.clone())
            .map_err(|e| WorkflowStorageError::Validation(format!("Invalid dag_edges: {e}")))?;

    let dag = crate::integrations::providers::workflow::WorkflowDag {
        nodes: nodes.clone(),
        edges: edges.clone(),
    };
    dag.validate_dag().map_err(|e| {
        WorkflowStorageError::Validation(format!("Workflow DAG validation failed: {e}"))
    })?;

    let nodes_bytes = serde_json::to_vec(dag_nodes).map_err(|e| {
        WorkflowStorageError::Validation(format!("Failed to serialize dag_nodes: {e}"))
    })?;
    let edges_bytes = serde_json::to_vec(dag_edges).map_err(|e| {
        WorkflowStorageError::Validation(format!("Failed to serialize dag_edges: {e}"))
    })?;
    let total_definition_bytes = trimmed_name.len() + nodes_bytes.len() + edges_bytes.len();

    if total_definition_bytes > MAX_WORKFLOW_DEFINITION_BYTES {
        anyhow::bail!(WorkflowStorageError::Validation(format!(
            "Workflow definition exceeds maximum limit of {} bytes (got {} bytes)",
            MAX_WORKFLOW_DEFINITION_BYTES, total_definition_bytes
        )));
    }

    Ok((trimmed_name.to_string(), total_definition_bytes))
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct WorkflowDefinition {
    pub id: Uuid,

    pub guild_id: String,

    pub name: String,

    pub dag_nodes: Value,

    pub dag_edges: Value,

    pub is_active: bool,

    pub version: i32,

    pub created_at: Timestamp,

    pub updated_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct WorkflowRunExecution {
    pub id: Uuid,

    pub workflow_id: Uuid,

    pub guild_id: String,

    pub trigger_event: String,

    pub status: String,

    pub logs: Value,

    pub created_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct GitLabSubscription {
    pub id: Uuid,

    pub guild_id: String,

    pub host: String,

    pub project_id: String,

    pub project_path: String,

    pub secret_token: String,

    pub discord_channel_id: String,

    pub created_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct VkSubscription {
    pub id: Uuid,

    pub guild_id: String,

    pub group_id: String,

    pub confirmation_code: String,

    pub secret_key: String,

    pub discord_channel_id: String,

    pub created_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct RedditSubscription {
    pub id: Uuid,

    pub guild_id: String,

    pub subreddit: String,

    pub discord_channel_id: String,

    pub filter_flair: Option<String>,

    pub min_score: i32,

    pub last_seen_fullname: Option<String>,

    pub created_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct GamingHubGameStatus {
    pub id: Uuid,

    pub game_id: String,

    pub region: String,

    pub server_name: String,

    pub status: String,

    pub player_count: i32,

    pub last_checked_at: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, sqlx::FromRow)]
pub struct SocialPublicationDraft {
    pub id: Uuid,

    pub guild_id: String,

    pub author_id: String,

    pub content: String,

    pub media_urls: Value,

    pub targets: Value,

    pub scheduled_at: Option<Timestamp>,

    pub approved_by: Option<String>,

    pub status: String,

    pub created_at: Timestamp,
}

pub const MAX_PENDING_SOCIAL_DRAFTS_PER_GUILD: usize = 200;
pub const MAX_SOCIAL_DRAFT_CONTENT_CHARS: usize = 4_000;
pub const MAX_SOCIAL_DRAFT_MEDIA_URLS: usize = 10;
pub const MAX_SOCIAL_DRAFT_MEDIA_URL_LEN: usize = 2_048;
pub const MAX_SOCIAL_DRAFT_TARGETS: usize = 10;
pub const ALLOWED_SOCIAL_TARGETS: &[&str] = &[
    "discord",
    "telegram",
    "vk",
    "twitter",
    "x",
    "facebook",
    "instagram",
    "mastodon",
    "bluesky",
    "youtube",
    "reddit",
    "linkedin",
];

#[derive(thiserror::Error, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SocialDraftApprovalError {
    #[error("draft not found")]
    NotFound,
    #[error("authors cannot approve their own publication drafts under two-person approval policy")]
    SelfApproval,
    #[error("draft has already been approved or is not in pending draft status")]
    AlreadyDecided,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SocialDraftsPage {
    #[serde(alias = "drafts")]
    pub items: Vec<SocialPublicationDraft>,
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SocialDraftCursor {
    pub guild_id: String,
    pub status: Option<String>,
    pub created_at: Timestamp,
    pub id: Uuid,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct AiGuildBudget {
    pub guild_id: String,

    pub monthly_token_limit: i64,

    pub used_tokens: i64,

    pub monthly_usd_limit: f64,

    pub used_usd: f64,

    pub is_halted: bool,

    pub reset_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct AiKnowledgeDocument {
    pub id: Uuid,

    pub guild_id: String,

    pub channel_acl: Value,

    pub title: String,

    pub content: String,

    pub source_type: String,

    pub created_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct AiMeteringEvent {
    pub id: Uuid,
    pub guild_id: String,
    pub provider: String,
    pub request_id: String,
    pub tokens: i64,
    pub usd: f64,
    pub created_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct McpToolAuthorization {
    pub id: Uuid,

    pub guild_id: String,

    pub tool_name: String,

    pub allowed_roles: Value,

    pub requires_approval: bool,

    pub enabled: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct PluginMarketplacePackage {
    pub id: Uuid,

    pub plugin_id: String,

    pub name: String,

    pub version: String,

    pub author: String,

    pub sha256_hash: String,

    pub manifest: Value,

    pub is_verified: bool,

    pub created_at: Timestamp,
}

pub const MAX_MARKETPLACE_PACKAGES_PER_PUBLISHER: usize = 100;
pub const MAX_MARKETPLACE_RELEASES_PER_PACKAGE: usize = 100;
pub const MAX_MARKETPLACE_MANIFEST_BYTES: usize = 16 * 1024; // 16 KiB
pub const MAX_MARKETPLACE_PLUGIN_ID_CHARS: usize = 64;
pub const MAX_MARKETPLACE_NAME_CHARS: usize = 120;
pub const MAX_MARKETPLACE_VERSION_CHARS: usize = 64;
pub const MAX_MARKETPLACE_AUTHOR_CHARS: usize = 64;
pub const DEFAULT_MARKETPLACE_PAGE_LIMIT: usize = 25;
pub const MAX_MARKETPLACE_PAGE_LIMIT: usize = 100;

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow, PartialEq, Eq)]
pub struct PluginMarketplaceRelease {
    pub plugin_id: String,
    pub version: String,
    pub sha256_hash: String,
    pub manifest: Value,
    pub is_verified: bool,
    pub published_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow, PartialEq, Eq)]
pub struct MarketplaceReleaseSummary {
    pub plugin_id: String,
    pub version: String,
    pub sha256_hash: String,
    pub is_verified: bool,
    pub published_at: Timestamp,
}

impl From<&PluginMarketplaceRelease> for MarketplaceReleaseSummary {
    fn from(release: &PluginMarketplaceRelease) -> Self {
        Self {
            plugin_id: release.plugin_id.clone(),
            version: release.version.clone(),
            sha256_hash: release.sha256_hash.chars().take(64).collect(),
            is_verified: release.is_verified,
            published_at: release.published_at,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct MarketplaceReleasesPage {
    pub releases: Vec<MarketplaceReleaseSummary>,
    pub next_cursor: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct MarketplaceReleaseCursor {
    plugin_id: String,
    published_at: Timestamp,
    version: String,
}

fn marketplace_release_cursor(
    plugin_id: &str,
    cursor: Option<&str>,
) -> anyhow::Result<Option<MarketplaceReleaseCursor>> {
    let Some(cursor) = cursor else {
        return Ok(None);
    };
    if cursor.len() > 2_048 {
        anyhow::bail!("Invalid marketplace release cursor length");
    }
    let decoded = base64url_decode_store_cursor(cursor)
        .map_err(|_| anyhow::anyhow!("Invalid marketplace release cursor"))?;
    let parsed: MarketplaceReleaseCursor = serde_json::from_slice(&decoded)
        .map_err(|_| anyhow::anyhow!("Invalid marketplace release cursor"))?;
    if parsed.plugin_id != plugin_id
        || parsed.version.is_empty()
        || parsed.version.chars().count() > MAX_MARKETPLACE_VERSION_CHARS
    {
        anyhow::bail!("Invalid marketplace release cursor");
    }
    Ok(Some(parsed))
}

fn marketplace_releases_page(
    mut releases: Vec<MarketplaceReleaseSummary>,
    limit: usize,
) -> anyhow::Result<MarketplaceReleasesPage> {
    let next_cursor = if releases.len() > limit {
        releases.truncate(limit);
        let last = &releases[limit - 1];
        let value = MarketplaceReleaseCursor {
            plugin_id: last.plugin_id.clone(),
            published_at: last.published_at,
            version: last.version.clone(),
        };
        Some(base64url_encode_store_cursor(&serde_json::to_vec(&value)?))
    } else {
        None
    };
    Ok(MarketplaceReleasesPage {
        releases,
        next_cursor,
    })
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow, PartialEq, Eq)]
pub struct MarketplacePackageSummary {
    pub id: Uuid,
    pub plugin_id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub sha256_hash: String,
    pub is_verified: bool,
    pub created_at: Timestamp,
}

impl From<PluginMarketplacePackage> for MarketplacePackageSummary {
    fn from(pkg: PluginMarketplacePackage) -> Self {
        Self {
            id: pkg.id,
            plugin_id: pkg.plugin_id,
            name: pkg.name,
            version: pkg.version,
            author: pkg.author,
            sha256_hash: pkg.sha256_hash,
            is_verified: pkg.is_verified,
            created_at: pkg.created_at,
        }
    }
}

impl From<&PluginMarketplacePackage> for MarketplacePackageSummary {
    fn from(pkg: &PluginMarketplacePackage) -> Self {
        Self {
            id: pkg.id,
            plugin_id: pkg.plugin_id.clone(),
            name: pkg.name.clone(),
            version: pkg.version.clone(),
            author: pkg.author.clone(),
            sha256_hash: pkg.sha256_hash.clone(),
            is_verified: pkg.is_verified,
            created_at: pkg.created_at,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct MarketplacePackagesPage {
    pub packages: Vec<MarketplacePackageSummary>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarketplacePackageCursor {
    pub created_at: Timestamp,
    pub id: Uuid,
}

pub fn encode_marketplace_package_cursor(created_at: &Timestamp, id: &Uuid) -> String {
    let payload = format!("v1|{}|{}", created_at.to_rfc3339(), id);
    base64url_encode_store_cursor(payload.as_bytes())
}

pub fn decode_marketplace_package_cursor(cursor: &str) -> anyhow::Result<MarketplacePackageCursor> {
    let trimmed = cursor.trim();
    if trimmed.is_empty() {
        anyhow::bail!("empty cursor");
    }
    if trimmed.len() > 512 {
        anyhow::bail!("cursor exceeds maximum allowed length");
    }
    let decoded = base64url_decode_store_cursor(trimmed).map_err(|e| {
        anyhow::anyhow!("invalid base64url encoding for marketplace package cursor: {e}")
    })?;
    let payload = String::from_utf8(decoded)
        .map_err(|e| anyhow::anyhow!("cursor is not valid UTF-8: {e}"))?;
    let parts: Vec<&str> = payload.split('|').collect();
    if parts.len() != 3 || parts[0] != "v1" {
        anyhow::bail!("invalid marketplace package cursor format: expected v1 format");
    }
    let created_at = Timestamp::parse_rfc3339(parts[1].trim())
        .map_err(|e| anyhow::anyhow!("invalid cursor created_at timestamp: {e}"))?;
    let id = Uuid::parse_str(parts[2].trim())
        .map_err(|e| anyhow::anyhow!("invalid cursor id uuid: {e}"))?;
    Ok(MarketplacePackageCursor { created_at, id })
}

pub fn validate_marketplace_package_input(
    pkg: &PluginMarketplacePackage,
) -> Result<(), &'static str> {
    let plugin_id = &pkg.plugin_id;
    if plugin_id.is_empty() || plugin_id.chars().count() > MAX_MARKETPLACE_PLUGIN_ID_CHARS {
        return Err("Invalid plugin_id: must be 1-64 characters");
    }
    for b in plugin_id.bytes() {
        if !matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_') {
            return Err(
                "Invalid plugin_id: must contain only lowercase alphanumeric characters, '-' or '_'",
            );
        }
    }

    let name = &pkg.name;
    if name.trim().is_empty() || name.chars().count() > MAX_MARKETPLACE_NAME_CHARS {
        return Err("Invalid package name: must be 1-120 characters");
    }
    if name.chars().any(|c| c.is_control()) {
        return Err("Invalid package name: control characters are not allowed");
    }

    let version = &pkg.version;
    if version.is_empty() || version.chars().count() > MAX_MARKETPLACE_VERSION_CHARS {
        return Err("Invalid package version: must be 1-64 characters");
    }
    if version.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("Invalid package version: whitespace and control characters are not allowed");
    }

    let author = &pkg.author;
    if author.trim().is_empty() || author.chars().count() > MAX_MARKETPLACE_AUTHOR_CHARS {
        return Err("Invalid package author: must be 1-64 characters");
    }
    if author.chars().any(|c| c.is_control()) {
        return Err("Invalid package author: control characters are not allowed");
    }

    let hash = &pkg.sha256_hash;
    if hash.is_empty()
        || hash.chars().count() > 64
        || hash.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err("Invalid sha256_hash: must be 1-64 non-whitespace characters");
    }

    if !pkg.manifest.is_object() {
        return Err("Marketplace manifest must be a JSON object");
    }
    let manifest_bytes = serde_json::to_vec(&pkg.manifest)
        .map_err(|_| "Failed to serialize marketplace manifest")?;
    if manifest_bytes.len() > MAX_MARKETPLACE_MANIFEST_BYTES {
        return Err("Marketplace manifest exceeds maximum size of 16384 bytes");
    }

    Ok(())
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct PluginGuildInstallation {
    pub id: Uuid,

    pub guild_id: String,

    pub plugin_id: String,

    pub version: String,

    pub enabled: bool,

    pub config: Value,

    pub installed_at: Timestamp,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct UnresolvedPluginInstallation {
    pub id: Uuid,
    pub guild_id: String,
    pub plugin_id: String,
    pub version: String,
    pub original_enabled: bool,
    pub config: Value,
    pub installed_at: Timestamp,
}

impl Storage {
    pub async fn connect(database_url: Option<&str>) -> anyhow::Result<Self> {
        match database_url {
            Some(url) => Ok(Self::Postgres(PostgresStore::connect(url).await?)),

            None => {
                tracing::warn!(
                    "DATABASE_URL is not set; using volatile in-memory configuration storage"
                );

                Ok(Self::Memory(MemoryStore::default()))
            }
        }
    }

    #[must_use]
    pub fn postgres(pool: sqlx::PgPool) -> Self {
        Self::Postgres(PostgresStore::new(pool))
    }

    #[must_use]
    pub fn postgres_with_crypto(
        pool: sqlx::PgPool,
        credential_crypto: Option<std::sync::Arc<crate::integrations::CredentialCrypto>>,
    ) -> Self {
        Self::Postgres(PostgresStore::with_credential_crypto(
            pool,
            credential_crypto,
        ))
    }

    pub fn set_credential_crypto(
        &mut self,
        credential_crypto: Option<std::sync::Arc<crate::integrations::CredentialCrypto>>,
    ) {
        if let Self::Postgres(store) = self {
            store.set_credential_crypto(credential_crypto);
        }
    }

    #[must_use]
    pub fn credential_crypto(
        &self,
    ) -> Option<&std::sync::Arc<crate::integrations::CredentialCrypto>> {
        match self {
            Self::Postgres(store) => store.credential_crypto(),
            Self::Memory(_) => None,
        }
    }

    #[must_use]
    pub fn memory() -> Self {
        Self::Memory(MemoryStore::default())
    }

    pub async fn get_module_settings(
        &self,

        guild_id: &str,

        module_id: &str,
    ) -> anyhow::Result<Option<GuildModuleSettings>> {
        match self {
            Self::Memory(store) => Ok(store.get_module_settings(guild_id, module_id)),

            Self::Postgres(store) => store.get_module_settings(guild_id, module_id).await,
        }
    }

    pub async fn get_module_settings_batch(
        &self,
        guild_id: &str,
        module_ids: &[String],
    ) -> anyhow::Result<HashMap<String, GuildModuleSettings>> {
        match self {
            Self::Memory(store) => Ok(store.get_module_settings_batch(guild_id, module_ids)),
            Self::Postgres(store) => store.get_module_settings_batch(guild_id, module_ids).await,
        }
    }

    pub fn inject_ping_failure(&self, fail: bool) {
        if let Self::Memory(store) = self {
            store.inject_ping_failure(fail);
        }
    }

    pub async fn ping(&self) -> anyhow::Result<()> {
        match self {
            Self::Memory(store) => {
                if store
                    .ping_failure_injected
                    .load(std::sync::atomic::Ordering::SeqCst)
                {
                    anyhow::bail!(
                        "connection to server at 'postgres-prod.internal' (10.0.0.5), port 5432 failed: password authentication failed for user 'rusty_prod'"
                    );
                }
                Ok(())
            }

            Self::Postgres(store) => store.ping().await,
        }
    }

    pub async fn set_module_settings(
        &self,

        guild_id: &str,

        module_id: &str,

        enabled: bool,

        config: Value,
    ) -> anyhow::Result<GuildModuleSettings> {
        match self {
            Self::Memory(store) => {
                Ok(store.set_module_settings(guild_id, module_id, enabled, config))
            }

            Self::Postgres(store) => {
                store
                    .set_module_settings(guild_id, module_id, enabled, config)
                    .await
            }
        }
    }

    pub async fn update_module_settings_with_audit(
        &self,

        params: UpdateModuleSettingsParams<'_>,
    ) -> anyhow::Result<GuildModuleSettings> {
        match self {
            Self::Memory(store) => store.update_module_settings_with_audit(params),

            Self::Postgres(store) => store.update_module_settings_with_audit(params).await,
        }
    }

    pub async fn patch_starboard_config_with_audit(
        &self,
        guild_id: &str,
        channel_id: &str,
        threshold: u32,
        actor_id: Option<&str>,
    ) -> anyhow::Result<GuildModuleSettings> {
        match self {
            Self::Memory(store) => {
                store.patch_starboard_config_with_audit(guild_id, channel_id, threshold, actor_id)
            }
            Self::Postgres(store) => {
                store
                    .patch_starboard_config_with_audit(guild_id, channel_id, threshold, actor_id)
                    .await
            }
        }
    }

    pub fn inject_audit_failure(&self, fail: bool) {
        if let Self::Memory(store) = self {
            store.inject_audit_failure(fail);
        }
    }

    pub async fn record_audit(
        &self,

        guild_id: Option<&str>,

        actor_id: Option<&str>,

        module_id: &str,

        event: &str,

        data: Value,
    ) -> anyhow::Result<()> {
        match self {
            Self::Memory(store) => store.record_audit(guild_id, actor_id, module_id, event, data),

            Self::Postgres(store) => {
                store
                    .record_audit(guild_id, actor_id, module_id, event, data)
                    .await
            }
        }
    }

    pub async fn list_audit_events(
        &self,
        guild_id: &str,
        limit: i64,
    ) -> anyhow::Result<Vec<AuditLogEntry>> {
        match self {
            Self::Memory(store) => Ok(store.list_audit_events(guild_id, limit)),

            Self::Postgres(store) => store.list_audit_events(guild_id, limit).await,
        }
    }

    pub async fn list_audit_events_page(
        &self,
        guild_id: &str,
        limit: usize,
        offset: usize,
    ) -> anyhow::Result<Vec<AuditLogEntry>> {
        match self {
            Self::Memory(store) => Ok(store.list_audit_events_page(guild_id, limit, offset)),
            Self::Postgres(store) => {
                let limit_i64 = i64::try_from(limit).unwrap_or(200);
                let offset_i64 = i64::try_from(offset).unwrap_or(0);
                store
                    .list_audit_events_page(guild_id, limit_i64, offset_i64)
                    .await
            }
        }
    }

    pub async fn count_audit_events(&self, guild_id: &str) -> anyhow::Result<u64> {
        match self {
            Self::Memory(store) => Ok(store.count_audit_events(guild_id)),
            Self::Postgres(store) => store.count_audit_events(guild_id).await,
        }
    }

    pub async fn prune_audit_events(&self, cutoff: Timestamp, limit: usize) -> anyhow::Result<u64> {
        match self {
            Self::Memory(store) => Ok(store.prune_audit_events(cutoff, limit)),
            Self::Postgres(store) => store.prune_audit_events(cutoff, limit).await,
        }
    }

    pub async fn get_member_progress(
        &self,

        guild_id: &str,

        user_id: &str,
    ) -> anyhow::Result<MemberProgress> {
        match self {
            Self::Memory(store) => {
                if store.is_progression_failure_injected() {
                    anyhow::bail!("simulated progression failure");
                }
                Ok(store.get_member_progress(guild_id, user_id))
            }

            Self::Postgres(store) => store.get_member_progress(guild_id, user_id).await,
        }
    }

    pub async fn has_member_progress(&self, guild_id: &str, user_id: &str) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => store.has_member_progress(guild_id, user_id),
            Self::Postgres(store) => store.has_member_progress(guild_id, user_id).await,
        }
    }

    pub fn inject_progression_failure(&self, fail: bool) {
        if let Self::Memory(store) = self {
            store.inject_progression_failure(fail);
        }
    }

    pub async fn erase_guild_user_data(
        &self,
        guild_id: &str,
        user_id: &str,
    ) -> anyhow::Result<UserErasureReport> {
        match self {
            Self::Memory(store) => Ok(store.erase_guild_user_data(guild_id, user_id)),
            Self::Postgres(store) => store.erase_guild_user_data(guild_id, user_id).await,
        }
    }

    pub async fn award_message_xp(
        &self,

        guild_id: &str,

        user_id: &str,

        amount: i64,

        cooldown_seconds: u32,
    ) -> anyhow::Result<XpAward> {
        match self {
            Self::Memory(store) => {
                Ok(store.award_message_xp(guild_id, user_id, amount, cooldown_seconds))
            }

            Self::Postgres(store) => {
                store
                    .award_message_xp(guild_id, user_id, amount, cooldown_seconds)
                    .await
            }
        }
    }

    pub async fn claim_daily(
        &self,

        guild_id: &str,

        user_id: &str,

        base_reward: i64,

        streak_bonus: i64,

        max_streak_bonus: i32,
    ) -> anyhow::Result<DailyClaimOutcome> {
        match self {
            Self::Memory(store) => Ok(store.claim_daily(
                guild_id,
                user_id,
                base_reward,
                streak_bonus,
                max_streak_bonus,
            )),

            Self::Postgres(store) => {
                store
                    .claim_daily(
                        guild_id,
                        user_id,
                        base_reward,
                        streak_bonus,
                        max_streak_bonus,
                    )
                    .await
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn claim_work_reward(
        &self,
        guild_id: &str,
        user_id: &str,
        interaction_id: Option<&str>,
        min_payout: i64,
        max_payout: i64,
        cooldown_seconds: u64,
        roll: Option<f64>,
    ) -> anyhow::Result<WorkClaimOutcome> {
        match self {
            Self::Memory(store) => Ok(store.claim_work_reward(
                guild_id,
                user_id,
                interaction_id,
                min_payout,
                max_payout,
                cooldown_seconds,
                roll,
            )),
            Self::Postgres(store) => {
                store
                    .claim_work_reward(
                        guild_id,
                        user_id,
                        interaction_id,
                        min_payout,
                        max_payout,
                        cooldown_seconds,
                        roll,
                    )
                    .await
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn claim_crime_reward(
        &self,
        guild_id: &str,
        user_id: &str,
        interaction_id: Option<&str>,
        min_payout: i64,
        max_payout: i64,
        success_rate: f64,
        payout_multiplier: f64,
        cooldown_seconds: u64,
        roll: Option<f64>,
    ) -> anyhow::Result<CrimeClaimOutcome> {
        match self {
            Self::Memory(store) => Ok(store.claim_crime_reward(
                guild_id,
                user_id,
                interaction_id,
                min_payout,
                max_payout,
                success_rate,
                payout_multiplier,
                cooldown_seconds,
                roll,
            )),
            Self::Postgres(store) => {
                store
                    .claim_crime_reward(
                        guild_id,
                        user_id,
                        interaction_id,
                        min_payout,
                        max_payout,
                        success_rate,
                        payout_multiplier,
                        cooldown_seconds,
                        roll,
                    )
                    .await
            }
        }
    }

    pub async fn transfer_coins(
        &self,

        guild_id: &str,

        sender_user_id: &str,

        recipient_user_id: &str,

        amount: i64,
    ) -> anyhow::Result<CoinTransferOutcome> {
        match self {
            Self::Memory(store) => {
                store.transfer_coins(guild_id, sender_user_id, recipient_user_id, amount)
            }

            Self::Postgres(store) => {
                store
                    .transfer_coins(guild_id, sender_user_id, recipient_user_id, amount)
                    .await
            }
        }
    }

    pub async fn give_reputation(
        &self,

        guild_id: &str,

        giver_user_id: &str,

        target_user_id: &str,

        amount: i64,

        cooldown_seconds: u32,
    ) -> anyhow::Result<ReputationGrantOutcome> {
        match self {
            Self::Memory(store) => Ok(store.give_reputation(
                guild_id,
                giver_user_id,
                target_user_id,
                amount,
                cooldown_seconds,
            )),

            Self::Postgres(store) => {
                store
                    .give_reputation(
                        guild_id,
                        giver_user_id,
                        target_user_id,
                        amount,
                        cooldown_seconds,
                    )
                    .await
            }
        }
    }

    pub async fn adjust_member_progress(
        &self,

        guild_id: &str,

        user_id: &str,

        xp_delta: i64,

        coins_delta: i64,

        reputation_delta: i64,
    ) -> anyhow::Result<MemberProgress> {
        match self {
            Self::Memory(store) => Ok(store.adjust_member_progress(
                guild_id,
                user_id,
                xp_delta,
                coins_delta,
                reputation_delta,
            )),

            Self::Postgres(store) => {
                store
                    .adjust_member_progress(
                        guild_id,
                        user_id,
                        xp_delta,
                        coins_delta,
                        reputation_delta,
                    )
                    .await
            }
        }
    }

    pub async fn adjust_member_progress_with_audit(
        &self,

        params: AdjustMemberProgressParams<'_>,
    ) -> anyhow::Result<MemberProgress> {
        match self {
            Self::Memory(store) => store.adjust_member_progress_with_audit(params),

            Self::Postgres(store) => store.adjust_member_progress_with_audit(params).await,
        }
    }

    pub async fn progression_leaderboard(
        &self,

        guild_id: &str,

        metric: ProgressMetric,

        limit: u8,
    ) -> anyhow::Result<Vec<MemberProgress>> {
        match self {
            Self::Memory(store) => Ok(store.progression_leaderboard(guild_id, metric, limit)),

            Self::Postgres(store) => store.progression_leaderboard(guild_id, metric, limit).await,
        }
    }

    pub async fn is_role_reward_granted(
        &self,

        guild_id: &str,

        user_id: &str,

        role_id: &str,
    ) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => Ok(store.is_role_reward_granted(guild_id, user_id, role_id)),

            Self::Postgres(store) => {
                store
                    .is_role_reward_granted(guild_id, user_id, role_id)
                    .await
            }
        }
    }

    pub async fn get_granted_role_rewards(
        &self,
        guild_id: &str,
        user_id: &str,
    ) -> anyhow::Result<std::collections::HashSet<String>> {
        match self {
            Self::Memory(store) => Ok(store.get_granted_role_rewards(guild_id, user_id)),
            Self::Postgres(store) => store.get_granted_role_rewards(guild_id, user_id).await,
        }
    }

    pub async fn record_role_reward_granted(
        &self,

        guild_id: &str,

        user_id: &str,

        role_id: &str,

        level: i64,
    ) -> anyhow::Result<()> {
        match self {
            Self::Memory(store) => {
                store.record_role_reward_granted(guild_id, user_id, role_id, level);

                Ok(())
            }

            Self::Postgres(store) => {
                store
                    .record_role_reward_granted(guild_id, user_id, role_id, level)
                    .await
            }
        }
    }

    pub async fn record_moderation_intent(
        &self,

        intent: &ModerationExecutionIntent,
    ) -> anyhow::Result<()> {
        match self {
            Self::Memory(store) => {
                store.record_moderation_intent(intent.clone());

                Ok(())
            }

            Self::Postgres(store) => store.record_moderation_intent(intent).await,
        }
    }

    pub async fn update_moderation_intent_step(
        &self,

        id: Uuid,

        step: &str,

        error: Option<&str>,
    ) -> anyhow::Result<()> {
        match self {
            Self::Memory(store) => {
                store.update_moderation_intent_step(id, step, error);

                Ok(())
            }

            Self::Postgres(store) => store.update_moderation_intent_step(id, step, error).await,
        }
    }

    pub async fn list_pending_moderation_intents(
        &self,

        kind: &str,

        step: &str,
    ) -> anyhow::Result<Vec<ModerationExecutionIntent>> {
        match self {
            Self::Memory(store) => Ok(store.list_pending_moderation_intents(kind, step)),

            Self::Postgres(store) => store.list_pending_moderation_intents(kind, step).await,
        }
    }

    pub async fn get_module_draft(
        &self,

        guild_id: &str,

        module_id: &str,
    ) -> anyhow::Result<Option<ModuleDraftConfig>> {
        match self {
            Self::Memory(store) => Ok(store.get_module_draft(guild_id, module_id)),

            Self::Postgres(store) => store.get_module_draft(guild_id, module_id).await,
        }
    }

    pub async fn set_module_draft(
        &self,

        guild_id: &str,

        module_id: &str,

        config: Value,

        updated_by: &str,
    ) -> anyhow::Result<ModuleDraftConfig> {
        match self {
            Self::Memory(store) => {
                Ok(store.set_module_draft(guild_id, module_id, config, updated_by))
            }

            Self::Postgres(store) => {
                store
                    .set_module_draft(guild_id, module_id, config, updated_by)
                    .await
            }
        }
    }

    pub async fn delete_module_draft(
        &self,

        guild_id: &str,

        module_id: &str,
    ) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => Ok(store.delete_module_draft(guild_id, module_id)),

            Self::Postgres(store) => store.delete_module_draft(guild_id, module_id).await,
        }
    }

    pub async fn create_appeal(
        &self,
        appeal: &ModerationAppeal,
    ) -> anyhow::Result<CreateAppealOutcome> {
        match self {
            Self::Memory(store) => Ok(store.create_appeal(appeal.clone())),

            Self::Postgres(store) => store.create_appeal(appeal).await,
        }
    }

    pub async fn list_appeals(
        &self,

        guild_id: &str,

        status: Option<&str>,
        limit: Option<i64>,
    ) -> anyhow::Result<Vec<ModerationAppeal>> {
        match self {
            Self::Memory(store) => {
                Ok(store.list_appeals(guild_id, status, limit.map(|l| l as usize)))
            }

            Self::Postgres(store) => store.list_appeals(guild_id, status, limit).await,
        }
    }

    pub async fn get_appeal(&self, appeal_id: Uuid) -> anyhow::Result<Option<ModerationAppeal>> {
        match self {
            Self::Memory(store) => Ok(store.get_appeal(appeal_id)),

            Self::Postgres(store) => store.get_appeal(appeal_id).await,
        }
    }

    pub async fn update_appeal_status(
        &self,
        guild_id: &str,
        appeal_id: Uuid,
        status: &str,
        staff_notes: Option<&str>,
    ) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => {
                Ok(store.update_appeal_status(guild_id, appeal_id, status, staff_notes))
            }

            Self::Postgres(store) => {
                store
                    .update_appeal_status(guild_id, appeal_id, status, staff_notes)
                    .await
            }
        }
    }

    pub async fn grant_timed_role(
        &self,

        guild_id: &str,

        user_id: &str,

        role_id: &str,

        expires_at: Timestamp,
    ) -> anyhow::Result<Uuid> {
        match self {
            Self::Memory(store) => {
                Ok(store.grant_timed_role(guild_id, user_id, role_id, expires_at))
            }

            Self::Postgres(store) => {
                store
                    .grant_timed_role(guild_id, user_id, role_id, expires_at)
                    .await
            }
        }
    }

    pub async fn get_active_timed_roles(
        &self,

        guild_id: &str,

        user_id: &str,
    ) -> anyhow::Result<Vec<TimedRoleGrant>> {
        match self {
            Self::Memory(store) => Ok(store.get_active_timed_roles(guild_id, user_id)),

            Self::Postgres(store) => store.get_active_timed_roles(guild_id, user_id).await,
        }
    }

    pub async fn save_persistent_roles(
        &self,

        guild_id: &str,

        user_id: &str,

        role_ids: &[String],
    ) -> anyhow::Result<()> {
        match self {
            Self::Memory(store) => {
                store.save_persistent_roles(guild_id, user_id, role_ids);

                Ok(())
            }

            Self::Postgres(store) => {
                store
                    .save_persistent_roles(guild_id, user_id, role_ids)
                    .await
            }
        }
    }

    pub async fn get_persistent_roles(
        &self,

        guild_id: &str,

        user_id: &str,
    ) -> anyhow::Result<Vec<String>> {
        match self {
            Self::Memory(store) => Ok(store.get_persistent_roles(guild_id, user_id)),

            Self::Postgres(store) => store.get_persistent_roles(guild_id, user_id).await,
        }
    }

    // Phase 2 & 3 storage methods

    pub async fn create_server_snapshot(
        &self,

        guild_id: &str,

        name: &str,

        snapshot_json: Value,

        created_by: &str,
    ) -> anyhow::Result<ServerSnapshot> {
        match self {
            Self::Memory(store) => {
                Ok(store.create_server_snapshot(guild_id, name, snapshot_json, created_by))
            }

            Self::Postgres(store) => {
                store
                    .create_server_snapshot(guild_id, name, snapshot_json, created_by)
                    .await
            }
        }
    }

    pub async fn list_server_snapshots(
        &self,

        guild_id: &str,
    ) -> anyhow::Result<Vec<ServerSnapshot>> {
        match self {
            Self::Memory(store) => Ok(store.list_server_snapshots(guild_id)),

            Self::Postgres(store) => store.list_server_snapshots(guild_id).await,
        }
    }

    pub async fn get_server_snapshot(
        &self,

        snapshot_id: Uuid,
    ) -> anyhow::Result<Option<ServerSnapshot>> {
        match self {
            Self::Memory(store) => Ok(store.get_server_snapshot(snapshot_id)),

            Self::Postgres(store) => store.get_server_snapshot(snapshot_id).await,
        }
    }

    pub async fn delete_server_snapshot(
        &self,
        guild_id: &str,
        snapshot_id: Uuid,
    ) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => Ok(store.delete_server_snapshot(guild_id, snapshot_id)),

            Self::Postgres(store) => store.delete_server_snapshot(guild_id, snapshot_id).await,
        }
    }

    pub async fn create_custom_automation(
        &self,

        guild_id: &str,

        name: &str,

        trigger_type: &str,

        conditions_json: Value,

        actions_json: Value,
    ) -> anyhow::Result<CustomAutomation> {
        match self {
            Self::Memory(store) => Ok(store.create_custom_automation(
                guild_id,
                name,
                trigger_type,
                conditions_json,
                actions_json,
            )),

            Self::Postgres(store) => {
                store
                    .create_custom_automation(
                        guild_id,
                        name,
                        trigger_type,
                        conditions_json,
                        actions_json,
                    )
                    .await
            }
        }
    }

    pub async fn list_custom_automations(
        &self,

        guild_id: &str,
    ) -> anyhow::Result<Vec<CustomAutomation>> {
        match self {
            Self::Memory(store) => Ok(store.list_custom_automations(guild_id)),

            Self::Postgres(store) => store.list_custom_automations(guild_id).await,
        }
    }

    pub async fn delete_custom_automation(
        &self,
        guild_id: &str,
        automation_id: Uuid,
    ) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => Ok(store.delete_custom_automation(guild_id, automation_id)),

            Self::Postgres(store) => {
                store
                    .delete_custom_automation(guild_id, automation_id)
                    .await
            }
        }
    }

    pub async fn get_sticky_message(
        &self,

        guild_id: &str,

        channel_id: &str,
    ) -> anyhow::Result<Option<StickyMessage>> {
        match self {
            Self::Memory(store) => Ok(store.get_sticky_message(guild_id, channel_id)),

            Self::Postgres(store) => store.get_sticky_message(guild_id, channel_id).await,
        }
    }

    pub async fn set_sticky_message(
        &self,

        guild_id: &str,

        channel_id: &str,

        message_id: &str,

        content: &str,

        cooldown_seconds: i32,
    ) -> anyhow::Result<StickyMessage> {
        match self {
            Self::Memory(store) => Ok(store.set_sticky_message(
                guild_id,
                channel_id,
                message_id,
                content,
                cooldown_seconds,
            )),

            Self::Postgres(store) => {
                store
                    .set_sticky_message(guild_id, channel_id, message_id, content, cooldown_seconds)
                    .await
            }
        }
    }

    pub async fn delete_sticky_message(
        &self,

        guild_id: &str,

        channel_id: &str,
    ) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => Ok(store.delete_sticky_message(guild_id, channel_id)),

            Self::Postgres(store) => store.delete_sticky_message(guild_id, channel_id).await,
        }
    }

    pub async fn update_sticky_posted_message(
        &self,
        guild_id: &str,
        channel_id: &str,
        posted_message_id: &str,
        bumped_at: Timestamp,
        expected_generation: i64,
        expected_revision: Uuid,
    ) -> anyhow::Result<Option<StickyMessage>> {
        match self {
            Self::Memory(store) => Ok(store.update_sticky_posted_message(
                guild_id,
                channel_id,
                posted_message_id,
                bumped_at,
                expected_generation,
                expected_revision,
            )),
            Self::Postgres(store) => {
                store
                    .update_sticky_posted_message(
                        guild_id,
                        channel_id,
                        posted_message_id,
                        bumped_at,
                        expected_generation,
                        expected_revision,
                    )
                    .await
            }
        }
    }

    pub async fn create_community_poll(
        &self,

        guild_id: &str,

        channel_id: &str,

        question: &str,

        options: &[String],

        is_anonymous: bool,

        expires_at: Timestamp,
    ) -> anyhow::Result<CommunityPoll> {
        validate_poll_input(question, options)?;

        match self {
            Self::Memory(store) => store.create_community_poll(
                guild_id,
                channel_id,
                question,
                options,
                is_anonymous,
                expires_at,
            ),

            Self::Postgres(store) => {
                store
                    .create_community_poll(
                        guild_id,
                        channel_id,
                        question,
                        options,
                        is_anonymous,
                        expires_at,
                    )
                    .await
            }
        }
    }

    pub async fn get_community_poll(&self, poll_id: Uuid) -> anyhow::Result<Option<CommunityPoll>> {
        match self {
            Self::Memory(store) => Ok(store.get_community_poll(poll_id)),

            Self::Postgres(store) => store.get_community_poll(poll_id).await,
        }
    }

    pub async fn vote_community_poll(
        &self,

        guild_id: &str,

        poll_id: Uuid,

        user_id: &str,

        option_idx: usize,
    ) -> anyhow::Result<Option<CommunityPoll>> {
        match self {
            Self::Memory(store) => {
                store.vote_community_poll(guild_id, poll_id, user_id, option_idx)
            }

            Self::Postgres(store) => {
                store
                    .vote_community_poll(guild_id, poll_id, user_id, option_idx)
                    .await
            }
        }
    }

    pub async fn create_giveaway(
        &self,

        guild_id: &str,

        channel_id: &str,

        prize: &str,

        winners_count: i32,

        expires_at: Timestamp,
    ) -> anyhow::Result<Giveaway> {
        match self {
            Self::Memory(store) => {
                Ok(store.create_giveaway(guild_id, channel_id, prize, winners_count, expires_at))
            }

            Self::Postgres(store) => {
                store
                    .create_giveaway(guild_id, channel_id, prize, winners_count, expires_at)
                    .await
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn create_giveaway_with_id(
        &self,
        id: Uuid,
        guild_id: &str,
        channel_id: &str,
        prize: &str,
        winners_count: i32,
        expires_at: Timestamp,
        created_by_user_id: Option<&str>,
    ) -> anyhow::Result<Giveaway> {
        match self {
            Self::Memory(store) => Ok(store.create_giveaway_with_id(
                id,
                guild_id,
                channel_id,
                prize,
                winners_count,
                expires_at,
                created_by_user_id,
            )),
            Self::Postgres(store) => {
                store
                    .create_giveaway_with_id(
                        id,
                        guild_id,
                        channel_id,
                        prize,
                        winners_count,
                        expires_at,
                        created_by_user_id,
                    )
                    .await
            }
        }
    }

    pub async fn get_giveaway(&self, giveaway_id: Uuid) -> anyhow::Result<Option<Giveaway>> {
        match self {
            Self::Memory(store) => Ok(store.get_giveaway(giveaway_id)),

            Self::Postgres(store) => store.get_giveaway(giveaway_id).await,
        }
    }

    pub async fn join_giveaway(&self, giveaway_id: Uuid, user_id: &str) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => Ok(store.join_giveaway(giveaway_id, user_id)),

            Self::Postgres(store) => store.join_giveaway(giveaway_id, user_id).await,
        }
    }

    pub async fn finish_giveaway_detailed(
        &self,
        giveaway_id: Uuid,
    ) -> anyhow::Result<FinishGiveawayOutcome> {
        match self {
            Self::Memory(store) => store.finish_giveaway_detailed(giveaway_id),
            Self::Postgres(store) => store.finish_giveaway_detailed(giveaway_id).await,
        }
    }

    pub async fn finish_giveaway(&self, giveaway_id: Uuid) -> anyhow::Result<Vec<String>> {
        match self {
            Self::Memory(store) => store.finish_giveaway(giveaway_id),
            Self::Postgres(store) => store.finish_giveaway(giveaway_id).await,
        }
    }

    pub async fn reroll_giveaway(&self, giveaway_id: Uuid) -> anyhow::Result<Vec<String>> {
        match self {
            Self::Memory(store) => store.reroll_giveaway(giveaway_id),

            Self::Postgres(store) => store.reroll_giveaway(giveaway_id).await,
        }
    }

    pub async fn finish_expired_giveaways(&self) -> anyhow::Result<Vec<(Giveaway, Vec<String>)>> {
        match self {
            Self::Memory(store) => store.finish_expired_giveaways(),
            Self::Postgres(store) => store.finish_expired_giveaways().await,
        }
    }

    pub async fn get_tag(&self, guild_id: &str, name: &str) -> anyhow::Result<Option<TagRecord>> {
        match self {
            Self::Memory(store) => store.get_tag(guild_id, name),
            Self::Postgres(store) => store.get_tag(guild_id, name).await,
        }
    }

    pub async fn set_tag(&self, guild_id: &str, tag: TagRecord) -> anyhow::Result<()> {
        match self {
            Self::Memory(store) => store.set_tag(guild_id, tag),
            Self::Postgres(store) => store.set_tag(guild_id, tag).await,
        }
    }

    pub async fn delete_tag(&self, guild_id: &str, name: &str) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => store.delete_tag(guild_id, name),
            Self::Postgres(store) => store.delete_tag(guild_id, name).await,
        }
    }

    pub async fn upsert_reaction_role_binding(
        &self,
        binding: ReactionRoleBinding,
    ) -> anyhow::Result<ReactionRoleBinding> {
        match self {
            Self::Memory(store) => store.upsert_reaction_role_binding(binding),
            Self::Postgres(store) => store.upsert_reaction_role_binding(binding).await,
        }
    }

    pub async fn get_reaction_role_binding(
        &self,
        guild_id: &str,
        message_id: &str,
        emoji_key: &str,
    ) -> anyhow::Result<Option<ReactionRoleBinding>> {
        match self {
            Self::Memory(store) => store.get_reaction_role_binding(guild_id, message_id, emoji_key),
            Self::Postgres(store) => {
                store
                    .get_reaction_role_binding(guild_id, message_id, emoji_key)
                    .await
            }
        }
    }

    pub async fn delete_reaction_role_binding(
        &self,
        guild_id: &str,
        message_id: &str,
        emoji_key: &str,
    ) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => {
                store.delete_reaction_role_binding(guild_id, message_id, emoji_key)
            }
            Self::Postgres(store) => {
                store
                    .delete_reaction_role_binding(guild_id, message_id, emoji_key)
                    .await
            }
        }
    }

    pub async fn delete_reaction_role_binding_by_id(
        &self,
        guild_id: &str,
        binding_id: Uuid,
    ) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => store.delete_reaction_role_binding_by_id(guild_id, binding_id),
            Self::Postgres(store) => {
                store
                    .delete_reaction_role_binding_by_id(guild_id, binding_id)
                    .await
            }
        }
    }

    pub async fn list_reaction_role_bindings(
        &self,
        guild_id: &str,
    ) -> anyhow::Result<Vec<ReactionRoleBinding>> {
        match self {
            Self::Memory(store) => store.list_reaction_role_bindings(guild_id),
            Self::Postgres(store) => store.list_reaction_role_bindings(guild_id).await,
        }
    }

    pub async fn record_reaction_role_grant(
        &self,
        guild_id: &str,
        user_id: &str,
        role_id: &str,
        binding_id: Uuid,
        granted_by_bot: bool,
    ) -> anyhow::Result<ReactionRoleGrant> {
        match self {
            Self::Memory(store) => store.record_reaction_role_grant(
                guild_id,
                user_id,
                role_id,
                binding_id,
                granted_by_bot,
            ),
            Self::Postgres(store) => {
                store
                    .record_reaction_role_grant(
                        guild_id,
                        user_id,
                        role_id,
                        binding_id,
                        granted_by_bot,
                    )
                    .await
            }
        }
    }

    pub async fn release_reaction_role_grant(
        &self,
        guild_id: &str,
        user_id: &str,
        role_id: &str,
        binding_id: Uuid,
    ) -> anyhow::Result<ReleaseReactionRoleGrantOutcome> {
        match self {
            Self::Memory(store) => {
                store.release_reaction_role_grant(guild_id, user_id, role_id, binding_id)
            }
            Self::Postgres(store) => {
                store
                    .release_reaction_role_grant(guild_id, user_id, role_id, binding_id)
                    .await
            }
        }
    }

    pub async fn list_active_reaction_role_grants_for_user_role(
        &self,
        guild_id: &str,
        user_id: &str,
        role_id: &str,
    ) -> anyhow::Result<Vec<ReactionRoleGrant>> {
        match self {
            Self::Memory(store) => {
                store.list_active_reaction_role_grants_for_user_role(guild_id, user_id, role_id)
            }
            Self::Postgres(store) => {
                store
                    .list_active_reaction_role_grants_for_user_role(guild_id, user_id, role_id)
                    .await
            }
        }
    }

    pub async fn list_reaction_role_grants_for_binding(
        &self,
        guild_id: &str,
        binding_id: Uuid,
    ) -> anyhow::Result<Vec<ReactionRoleGrant>> {
        match self {
            Self::Memory(store) => {
                store.list_reaction_role_grants_for_binding(guild_id, binding_id)
            }
            Self::Postgres(store) => {
                store
                    .list_reaction_role_grants_for_binding(guild_id, binding_id)
                    .await
            }
        }
    }

    pub async fn list_user_reaction_role_grants(
        &self,
        guild_id: &str,
        user_id: &str,
    ) -> anyhow::Result<Vec<ReactionRoleGrant>> {
        match self {
            Self::Memory(store) => store.list_user_reaction_role_grants(guild_id, user_id),
            Self::Postgres(store) => {
                store
                    .list_user_reaction_role_grants(guild_id, user_id)
                    .await
            }
        }
    }

    pub async fn create_quote(&self, quote: QuoteRecord) -> anyhow::Result<QuoteRecord> {
        match self {
            Self::Memory(store) => store.create_quote(quote),
            Self::Postgres(store) => store.create_quote(quote).await,
        }
    }

    pub async fn get_random_quote(&self, guild_id: &str) -> anyhow::Result<Option<QuoteRecord>> {
        match self {
            Self::Memory(store) => store.get_random_quote(guild_id),
            Self::Postgres(store) => store.get_random_quote(guild_id).await,
        }
    }

    pub async fn list_quotes(
        &self,
        guild_id: &str,
        limit: usize,
    ) -> anyhow::Result<Vec<QuoteRecord>> {
        match self {
            Self::Memory(store) => store.list_quotes(guild_id, limit),
            Self::Postgres(store) => store.list_quotes(guild_id, limit).await,
        }
    }

    pub async fn list_user_quotes(
        &self,
        guild_id: &str,
        user_id: &str,
    ) -> anyhow::Result<Vec<QuoteRecord>> {
        match self {
            Self::Memory(store) => store.list_user_quotes(guild_id, user_id),
            Self::Postgres(store) => store.list_user_quotes(guild_id, user_id).await,
        }
    }

    pub async fn delete_quote(&self, guild_id: &str, quote_id: Uuid) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => store.delete_quote(guild_id, quote_id),
            Self::Postgres(store) => store.delete_quote(guild_id, quote_id).await,
        }
    }

    pub async fn set_birthday(&self, birthday: BirthdayRecord) -> anyhow::Result<BirthdayRecord> {
        match self {
            Self::Memory(store) => store.set_birthday(birthday),
            Self::Postgres(store) => store.set_birthday(birthday).await,
        }
    }

    pub async fn get_birthday(
        &self,
        guild_id: &str,
        user_id: &str,
    ) -> anyhow::Result<Option<BirthdayRecord>> {
        match self {
            Self::Memory(store) => store.get_birthday(guild_id, user_id),
            Self::Postgres(store) => store.get_birthday(guild_id, user_id).await,
        }
    }

    pub async fn list_upcoming_birthdays(
        &self,
        guild_id: &str,
        limit: usize,
    ) -> anyhow::Result<Vec<BirthdayRecord>> {
        match self {
            Self::Memory(store) => store.list_upcoming_birthdays(guild_id, limit),
            Self::Postgres(store) => store.list_upcoming_birthdays(guild_id, limit).await,
        }
    }

    pub async fn list_upcoming_birthdays_at(
        &self,
        guild_id: &str,
        limit: usize,
        today: Date,
    ) -> anyhow::Result<Vec<BirthdayRecord>> {
        match self {
            Self::Memory(store) => store.list_upcoming_birthdays_at(guild_id, limit, today),
            Self::Postgres(store) => {
                store
                    .list_upcoming_birthdays_at(guild_id, limit, today)
                    .await
            }
        }
    }

    pub async fn delete_birthday(&self, guild_id: &str, user_id: &str) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => store.delete_birthday(guild_id, user_id),
            Self::Postgres(store) => store.delete_birthday(guild_id, user_id).await,
        }
    }

    pub async fn set_afk(&self, afk: AfkRecord) -> anyhow::Result<AfkRecord> {
        match self {
            Self::Memory(store) => store.set_afk(afk),
            Self::Postgres(store) => store.set_afk(afk).await,
        }
    }

    pub async fn get_afk(
        &self,
        guild_id: &str,
        user_id: &str,
    ) -> anyhow::Result<Option<AfkRecord>> {
        match self {
            Self::Memory(store) => store.get_afk(guild_id, user_id),
            Self::Postgres(store) => store.get_afk(guild_id, user_id).await,
        }
    }

    pub async fn clear_afk(&self, guild_id: &str, user_id: &str) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => store.clear_afk(guild_id, user_id),
            Self::Postgres(store) => store.clear_afk(guild_id, user_id).await,
        }
    }

    pub async fn record_starboard_entry(
        &self,

        guild_id: &str,

        source_channel_id: &str,

        source_message_id: &str,

        starboard_message_id: &str,

        reaction_count: i32,
    ) -> anyhow::Result<StarboardEntry> {
        match self {
            Self::Memory(store) => Ok(store.record_starboard_entry(
                guild_id,
                source_channel_id,
                source_message_id,
                starboard_message_id,
                reaction_count,
            )),

            Self::Postgres(store) => {
                store
                    .record_starboard_entry(
                        guild_id,
                        source_channel_id,
                        source_message_id,
                        starboard_message_id,
                        reaction_count,
                    )
                    .await
            }
        }
    }

    pub async fn get_starboard_entry(
        &self,

        guild_id: &str,

        source_message_id: &str,
    ) -> anyhow::Result<Option<StarboardEntry>> {
        match self {
            Self::Memory(store) => Ok(store.get_starboard_entry(guild_id, source_message_id)),

            Self::Postgres(store) => store.get_starboard_entry(guild_id, source_message_id).await,
        }
    }

    pub async fn list_store_items(&self, guild_id: &str) -> anyhow::Result<Vec<StoreItem>> {
        match self {
            Self::Memory(store) => Ok(store.list_store_items(guild_id)),

            Self::Postgres(store) => store.list_store_items(guild_id).await,
        }
    }

    pub async fn list_store_items_page(
        &self,
        guild_id: &str,
        limit: usize,
        cursor: Option<&str>,
    ) -> anyhow::Result<StoreItemsPage> {
        let limit = limit.clamp(1, 50);
        let decoded_cursor = match cursor {
            Some(raw) => {
                let cur = decode_store_item_cursor(raw)?;
                if cur.guild_id != guild_id {
                    anyhow::bail!("cursor guild_id mismatch");
                }
                Some(cur)
            }
            None => None,
        };

        match self {
            Self::Memory(store) => {
                let cursor_ref = decoded_cursor.as_ref().map(|c| (&c.created_at, &c.id));
                Ok(store.list_store_items_page(guild_id, limit, cursor_ref))
            }
            Self::Postgres(store) => {
                let cursor_ref = decoded_cursor.as_ref().map(|c| (&c.created_at, &c.id));
                store
                    .list_store_items_page(guild_id, limit, cursor_ref)
                    .await
            }
        }
    }

    pub async fn list_store_item_names_by_ids(
        &self,
        guild_id: &str,
        item_ids: &[Uuid],
    ) -> anyhow::Result<std::collections::HashMap<Uuid, String>> {
        match self {
            Self::Memory(store) => Ok(store.list_store_item_names_by_ids(guild_id, item_ids)),
            Self::Postgres(store) => store.list_store_item_names_by_ids(guild_id, item_ids).await,
        }
    }

    pub async fn find_store_item(
        &self,
        guild_id: &str,
        item_ref: &str,
    ) -> anyhow::Result<Option<StoreItem>> {
        match self {
            Self::Memory(store) => store.find_store_item(guild_id, item_ref),
            Self::Postgres(store) => store.find_store_item(guild_id, item_ref).await,
        }
    }

    pub async fn create_store_item(
        &self,

        guild_id: &str,

        name: &str,

        description: &str,

        price: i64,

        role_id: Option<&str>,

        stock: Option<i32>,
    ) -> anyhow::Result<StoreItem> {
        anyhow::ensure!(price >= 0, "price must be non-negative");
        anyhow::ensure!(stock.is_none_or(|n| n >= 0), "stock must be non-negative");
        let name_trimmed = name.trim();
        anyhow::ensure!(
            !name_trimmed.is_empty() && name_trimmed.chars().count() <= MAX_STORE_ITEM_NAME_LEN,
            "store item name must be between 1 and {MAX_STORE_ITEM_NAME_LEN} characters"
        );
        anyhow::ensure!(
            description.chars().count() <= MAX_STORE_ITEM_DESCRIPTION_LEN,
            "store item description cannot exceed {MAX_STORE_ITEM_DESCRIPTION_LEN} characters"
        );
        if let Some(r_id) = role_id {
            validate_snowflake("role_id", r_id)?;
        }

        match self {
            Self::Memory(store) => {
                store.create_store_item(guild_id, name, description, price, role_id, stock)
            }

            Self::Postgres(store) => {
                store
                    .create_store_item(guild_id, name, description, price, role_id, stock)
                    .await
            }
        }
    }

    pub async fn purchase_store_item(
        &self,
        guild_id: &str,
        user_id: &str,
        item_id: Uuid,
        interaction_id: Option<&str>,
    ) -> anyhow::Result<(StoreItem, StorePurchase, i64)> {
        match self {
            Self::Memory(store) => {
                store.purchase_store_item(guild_id, user_id, item_id, interaction_id)
            }
            Self::Postgres(store) => {
                store
                    .purchase_store_item(guild_id, user_id, item_id, interaction_id)
                    .await
            }
        }
    }

    pub async fn get_store_purchase(
        &self,
        purchase_id: Uuid,
    ) -> anyhow::Result<Option<StorePurchase>> {
        match self {
            Self::Memory(store) => Ok(store.get_store_purchase(purchase_id)),

            Self::Postgres(store) => store.get_store_purchase(purchase_id).await,
        }
    }

    pub async fn list_store_purchases_page(
        &self,
        guild_id: &str,
        user_id: Option<&str>,
        limit: usize,
        cursor: Option<(&Timestamp, &Uuid)>,
    ) -> anyhow::Result<StorePurchasesPage> {
        match self {
            Self::Memory(store) => {
                Ok(store.list_store_purchases_page(guild_id, user_id, limit, cursor))
            }
            Self::Postgres(store) => {
                store
                    .list_store_purchases_page(guild_id, user_id, limit, cursor)
                    .await
            }
        }
    }

    pub async fn list_store_purchases(
        &self,
        guild_id: &str,
        user_id: Option<&str>,
    ) -> anyhow::Result<Vec<StorePurchase>> {
        match self {
            Self::Memory(store) => Ok(store.list_store_purchases(guild_id, user_id)),

            Self::Postgres(store) => store.list_store_purchases(guild_id, user_id).await,
        }
    }

    pub fn insert_store_purchase_for_test(&self, purchase: StorePurchase) {
        if let Self::Memory(store) = self {
            store.insert_store_purchase_for_test(purchase);
        }
    }

    pub fn insert_store_item_for_test(&self, item: StoreItem) {
        if let Self::Memory(store) = self {
            store.insert_store_item_for_test(item);
        }
    }

    pub async fn claim_store_role_delivery(&self, purchase_id: Uuid) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => store.claim_store_role_delivery(purchase_id),
            Self::Postgres(store) => store.claim_store_role_delivery(purchase_id).await,
        }
    }

    pub async fn update_store_purchase_fulfillment(
        &self,
        purchase_id: Uuid,
        status: &str,
        failure_reason: Option<&str>,
        fulfilled_at: Option<Timestamp>,
    ) -> anyhow::Result<()> {
        match self {
            Self::Memory(store) => store.update_store_purchase_fulfillment(
                purchase_id,
                status,
                failure_reason,
                fulfilled_at,
            ),

            Self::Postgres(store) => {
                store
                    .update_store_purchase_fulfillment(
                        purchase_id,
                        status,
                        failure_reason,
                        fulfilled_at,
                    )
                    .await
            }
        }
    }

    pub async fn prune_economy_purchase_requests(
        &self,
        cutoff: Timestamp,
        limit: usize,
    ) -> anyhow::Result<u64> {
        match self {
            Self::Memory(store) => Ok(store.prune_economy_purchase_requests(cutoff, limit)),
            Self::Postgres(store) => store.prune_economy_purchase_requests(cutoff, limit).await,
        }
    }

    pub async fn prune_economy_idempotency(
        &self,
        cutoff: Timestamp,
        limit: usize,
    ) -> anyhow::Result<u64> {
        match self {
            Self::Memory(store) => Ok(store.prune_economy_idempotency(cutoff, limit)),
            Self::Postgres(store) => store.prune_economy_idempotency(cutoff, limit).await,
        }
    }

    pub async fn record_member_identity_change(
        &self,
        guild_id: &str,
        user_id: &str,
        kind: &str,
        old_value: Option<&str>,
        new_value: Option<&str>,
        retention_days: i64,
    ) -> anyhow::Result<Option<MemberIdentityRecord>> {
        match self {
            Self::Memory(store) => store.record_member_identity_change(
                guild_id,
                user_id,
                kind,
                old_value,
                new_value,
                retention_days,
            ),
            Self::Postgres(store) => {
                store
                    .record_member_identity_change(
                        guild_id,
                        user_id,
                        kind,
                        old_value,
                        new_value,
                        retention_days,
                    )
                    .await
            }
        }
    }

    pub async fn get_member_identity_history(
        &self,
        guild_id: &str,
        user_id: &str,
        limit: usize,
    ) -> anyhow::Result<Vec<MemberIdentityRecord>> {
        match self {
            Self::Memory(store) => store.get_member_identity_history(guild_id, user_id, limit),
            Self::Postgres(store) => {
                store
                    .get_member_identity_history(guild_id, user_id, limit)
                    .await
            }
        }
    }

    pub async fn cleanup_expired_identity_history(&self) -> anyhow::Result<u64> {
        match self {
            Self::Memory(store) => Ok(store.cleanup_expired_identity_history()),
            Self::Postgres(store) => store.cleanup_expired_identity_history().await,
        }
    }

    pub fn insert_raw_identity_record(&self, record: MemberIdentityRecord) {
        if let Self::Memory(store) = self {
            store.insert_raw_identity_record(record);
        }
    }

    pub fn raw_identity_history_count(&self) -> Option<usize> {
        match self {
            Self::Memory(store) => Some(store.raw_identity_history_count()),
            Self::Postgres(_) => None,
        }
    }

    pub async fn list_policy_rules(
        &self,
        guild_id: &str,
    ) -> anyhow::Result<Vec<CommandPolicyRule>> {
        match self {
            Self::Memory(store) => store.list_policy_rules(guild_id),
            Self::Postgres(store) => store.list_policy_rules(guild_id).await,
        }
    }

    pub async fn upsert_policy_rule(
        &self,
        rule: CommandPolicyRule,
        actor_id: Option<&str>,
    ) -> anyhow::Result<CommandPolicyRule> {
        match self {
            Self::Memory(store) => store.upsert_policy_rule(rule, actor_id),
            Self::Postgres(store) => store.upsert_policy_rule(rule, actor_id).await,
        }
    }

    pub async fn delete_policy_rule(
        &self,
        guild_id: &str,
        rule_id: Uuid,
        actor_id: Option<&str>,
    ) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => store.delete_policy_rule(guild_id, rule_id, actor_id),
            Self::Postgres(store) => store.delete_policy_rule(guild_id, rule_id, actor_id).await,
        }
    }

    pub async fn reset_policy_rules(
        &self,
        guild_id: &str,
        actor_id: Option<&str>,
    ) -> anyhow::Result<usize> {
        match self {
            Self::Memory(store) => store.reset_policy_rules(guild_id, actor_id),
            Self::Postgres(store) => store.reset_policy_rules(guild_id, actor_id).await,
        }
    }

    pub async fn replace_policy_rules(
        &self,
        guild_id: &str,
        expected_revision: Option<i64>,
        rules: Vec<CommandPolicyRule>,
        actor_id: Option<&str>,
    ) -> anyhow::Result<Vec<CommandPolicyRule>> {
        match self {
            Self::Memory(store) => {
                store.replace_policy_rules(guild_id, expected_revision, rules, actor_id)
            }
            Self::Postgres(store) => {
                store
                    .replace_policy_rules(guild_id, expected_revision, rules, actor_id)
                    .await
            }
        }
    }

    pub async fn get_policy_revision(&self, guild_id: &str) -> anyhow::Result<i64> {
        match self {
            Self::Memory(store) => store.get_policy_revision(guild_id),
            Self::Postgres(store) => store.get_policy_revision(guild_id).await,
        }
    }

    pub async fn bump_policy_revision(&self, guild_id: &str) -> anyhow::Result<i64> {
        match self {
            Self::Memory(store) => store.bump_policy_revision(guild_id),
            Self::Postgres(store) => store.bump_policy_revision(guild_id).await,
        }
    }

    pub async fn get_duty_settings(
        &self,
        guild_id: &str,
    ) -> anyhow::Result<Option<ModeratorDutySettings>> {
        match self {
            Self::Memory(store) => store.get_duty_settings(guild_id),
            Self::Postgres(store) => store.get_duty_settings(guild_id).await,
        }
    }

    pub async fn upsert_duty_settings(
        &self,
        settings: ModeratorDutySettings,
    ) -> anyhow::Result<ModeratorDutySettings> {
        match self {
            Self::Memory(store) => store.upsert_duty_settings(settings),
            Self::Postgres(store) => store.upsert_duty_settings(settings).await,
        }
    }

    /// Replaces the observed settings and queues grants for an outgoing role together.
    /// A missing expected version requires an absent row. A missing result indicates a conflict.
    pub async fn replace_duty_settings(
        &self,
        settings: ModeratorDutySettings,
        expected_version: Option<i64>,
    ) -> anyhow::Result<Option<ModeratorDutySettings>> {
        match self {
            Self::Memory(store) => store.replace_duty_settings(settings, expected_version),
            Self::Postgres(store) => {
                store
                    .replace_duty_settings(settings, expected_version)
                    .await
            }
        }
    }

    pub async fn get_duty_profile(
        &self,
        guild_id: &str,
        user_id: &str,
    ) -> anyhow::Result<Option<ModeratorDutyProfile>> {
        match self {
            Self::Memory(store) => store.get_duty_profile(guild_id, user_id),
            Self::Postgres(store) => store.get_duty_profile(guild_id, user_id).await,
        }
    }

    pub async fn list_duty_profiles(
        &self,
        guild_id: &str,
    ) -> anyhow::Result<Vec<ModeratorDutyProfile>> {
        match self {
            Self::Memory(store) => store.list_duty_profiles(guild_id),
            Self::Postgres(store) => store.list_duty_profiles(guild_id).await,
        }
    }

    pub async fn list_guilds_with_duty_profiles(&self) -> anyhow::Result<Vec<String>> {
        match self {
            Self::Memory(store) => store.list_guilds_with_duty_profiles(),
            Self::Postgres(store) => store.list_guilds_with_duty_profiles().await,
        }
    }

    pub async fn upsert_duty_profile(
        &self,
        profile: ModeratorDutyProfile,
    ) -> anyhow::Result<ModeratorDutyProfile> {
        match self {
            Self::Memory(store) => store.upsert_duty_profile(profile),
            Self::Postgres(store) => store.upsert_duty_profile(profile).await,
        }
    }

    pub async fn delete_duty_profile(&self, guild_id: &str, user_id: &str) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => store.delete_duty_profile(guild_id, user_id),
            Self::Postgres(store) => store.delete_duty_profile(guild_id, user_id).await,
        }
    }

    pub async fn get_duty_state(
        &self,
        guild_id: &str,
        user_id: &str,
    ) -> anyhow::Result<Option<ModeratorDutyState>> {
        match self {
            Self::Memory(store) => store.get_duty_state(guild_id, user_id),
            Self::Postgres(store) => store.get_duty_state(guild_id, user_id).await,
        }
    }

    pub async fn list_duty_states(
        &self,
        guild_id: &str,
    ) -> anyhow::Result<Vec<ModeratorDutyState>> {
        match self {
            Self::Memory(store) => store.list_duty_states(guild_id),
            Self::Postgres(store) => store.list_duty_states(guild_id).await,
        }
    }

    pub async fn upsert_duty_state(
        &self,
        state: ModeratorDutyState,
    ) -> anyhow::Result<ModeratorDutyState> {
        match self {
            Self::Memory(store) => store.upsert_duty_state(state),
            Self::Postgres(store) => store.upsert_duty_state(state).await,
        }
    }

    /// Persists a reconciliation outcome only for the profile that was reconciled.
    pub async fn upsert_current_duty_state(
        &self,
        profile: &ModeratorDutyProfile,
        state: ModeratorDutyState,
    ) -> anyhow::Result<()> {
        anyhow::ensure!(
            profile.guild_id == state.guild_id && profile.user_id == state.user_id,
            "Duty state does not match the profile"
        );
        match self {
            Self::Memory(store) => {
                store.upsert_current_duty_state(profile, state);
                Ok(())
            }
            Self::Postgres(store) => store.upsert_current_duty_state(profile, state).await,
        }
    }

    pub async fn get_duty_role_grant(
        &self,
        guild_id: &str,
        user_id: &str,
        role_id: &str,
    ) -> anyhow::Result<Option<ModeratorDutyRoleGrant>> {
        match self {
            Self::Memory(store) => store.get_duty_role_grant(guild_id, user_id, role_id),
            Self::Postgres(store) => store.get_duty_role_grant(guild_id, user_id, role_id).await,
        }
    }

    pub async fn upsert_duty_role_grant(
        &self,
        grant: ModeratorDutyRoleGrant,
    ) -> anyhow::Result<ModeratorDutyRoleGrant> {
        match self {
            Self::Memory(store) => store.upsert_duty_role_grant(grant),
            Self::Postgres(store) => store.upsert_duty_role_grant(grant).await,
        }
    }

    pub async fn record_duty_role_grant(
        &self,
        guild_id: &str,
        user_id: &str,
        role_id: &str,
        status: &str,
    ) -> anyhow::Result<()> {
        match self {
            Self::Memory(store) => store.record_duty_role_grant(guild_id, user_id, role_id, status),
            Self::Postgres(store) => {
                store
                    .record_duty_role_grant(guild_id, user_id, role_id, status)
                    .await
            }
        }
    }

    pub async fn duty_grant_policy_is_current(
        &self,
        settings: &ModeratorDutySettings,
        profile: &ModeratorDutyProfile,
    ) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => store.duty_grant_policy_is_current(settings, profile),
            Self::Postgres(store) => store.duty_grant_policy_is_current(settings, profile).await,
        }
    }

    /// Records possible ownership before a Discord PUT and leases it against concurrent cleanup.
    pub async fn begin_duty_role_grant(
        &self,
        settings: &ModeratorDutySettings,
        profile: &ModeratorDutyProfile,
    ) -> anyhow::Result<Option<ModeratorDutyRoleGrant>> {
        match self {
            Self::Memory(store) => store.begin_duty_role_grant(settings, profile),
            Self::Postgres(store) => store.begin_duty_role_grant(settings, profile).await,
        }
    }

    /// Releases the owned grant lease. A stale policy or profile queues the grant for cleanup.
    pub async fn finish_duty_role_grant(
        &self,
        settings: &ModeratorDutySettings,
        profile: &ModeratorDutyProfile,
        grant: &ModeratorDutyRoleGrant,
    ) -> anyhow::Result<bool> {
        let role_id = duty_policy_role(settings, profile)?;
        anyhow::ensure!(
            grant.guild_id == settings.guild_id
                && grant.user_id == profile.user_id
                && grant.role_id == role_id,
            "Duty grant lease does not match the policy and profile"
        );
        match self {
            Self::Memory(store) => Ok(store.finish_duty_role_grant(settings, profile, grant)),
            Self::Postgres(store) => store.finish_duty_role_grant(settings, profile, grant).await,
        }
    }

    /// Leases a pending revocation and returns the new generation used to complete it.
    pub async fn claim_duty_role_revocation(
        &self,
        grant: &ModeratorDutyRoleGrant,
    ) -> anyhow::Result<Option<ModeratorDutyRoleGrant>> {
        match self {
            Self::Memory(store) => Ok(store.claim_duty_role_revocation(grant)),
            Self::Postgres(store) => store.claim_duty_role_revocation(grant).await,
        }
    }

    /// Updates only the same grant generation observed before the Discord DELETE.
    pub async fn complete_duty_role_revocation(
        &self,
        grant: ModeratorDutyRoleGrant,
    ) -> anyhow::Result<bool> {
        anyhow::ensure!(
            matches!(
                grant.status.as_str(),
                "revoke_pending" | "revoked" | "failed"
            ),
            "invalid Duty role revocation status"
        );
        match self {
            Self::Memory(store) => Ok(store.complete_duty_role_revocation(grant)),
            Self::Postgres(store) => store.complete_duty_role_revocation(grant).await,
        }
    }

    pub async fn mark_duty_role_grants_for_revocation(
        &self,
        guild_id: &str,
        user_id: Option<&str>,
        role_id: Option<&str>,
    ) -> anyhow::Result<Vec<ModeratorDutyRoleGrant>> {
        match self {
            Self::Memory(store) => {
                store.mark_duty_role_grants_for_revocation(guild_id, user_id, role_id)
            }
            Self::Postgres(store) => {
                store
                    .mark_duty_role_grants_for_revocation(guild_id, user_id, role_id)
                    .await
            }
        }
    }

    pub async fn list_pending_duty_role_revocations(
        &self,
        guild_id: Option<&str>,
    ) -> anyhow::Result<Vec<ModeratorDutyRoleGrant>> {
        match self {
            Self::Memory(store) => store.list_pending_duty_role_revocations(guild_id),
            Self::Postgres(store) => store.list_pending_duty_role_revocations(guild_id).await,
        }
    }

    pub async fn get_recruitment_track(
        &self,
        guild_id: &str,
        track_id: Uuid,
    ) -> anyhow::Result<Option<RecruitmentTrack>> {
        match self {
            Self::Memory(store) => store.get_recruitment_track(guild_id, track_id),
            Self::Postgres(store) => store.get_recruitment_track(guild_id, track_id).await,
        }
    }

    pub async fn get_recruitment_track_by_slug(
        &self,
        guild_id: &str,
        slug: &str,
    ) -> anyhow::Result<Option<RecruitmentTrack>> {
        match self {
            Self::Memory(store) => store.get_recruitment_track_by_slug(guild_id, slug),
            Self::Postgres(store) => store.get_recruitment_track_by_slug(guild_id, slug).await,
        }
    }

    pub async fn list_recruitment_tracks(
        &self,
        guild_id: &str,
    ) -> anyhow::Result<Vec<RecruitmentTrack>> {
        match self {
            Self::Memory(store) => store.list_recruitment_tracks(guild_id),
            Self::Postgres(store) => store.list_recruitment_tracks(guild_id).await,
        }
    }

    pub async fn upsert_recruitment_track(
        &self,
        track: RecruitmentTrack,
    ) -> anyhow::Result<RecruitmentTrack> {
        match self {
            Self::Memory(store) => store.upsert_recruitment_track(track),
            Self::Postgres(store) => store.upsert_recruitment_track(track).await,
        }
    }

    pub async fn delete_recruitment_track(
        &self,
        guild_id: &str,
        track_id: Uuid,
    ) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => store.delete_recruitment_track(guild_id, track_id),
            Self::Postgres(store) => store.delete_recruitment_track(guild_id, track_id).await,
        }
    }

    pub async fn get_recruitment_application(
        &self,
        guild_id: &str,
        id: Uuid,
    ) -> anyhow::Result<Option<RecruitmentApplication>> {
        match self {
            Self::Memory(store) => store.get_recruitment_application(guild_id, id),
            Self::Postgres(store) => store.get_recruitment_application(guild_id, id).await,
        }
    }

    pub async fn list_recruitment_applications(
        &self,
        guild_id: &str,
        track_id: Option<Uuid>,
        status: Option<&str>,
        applicant_user_id: Option<&str>,
    ) -> anyhow::Result<Vec<RecruitmentApplication>> {
        match self {
            Self::Memory(store) => {
                store.list_recruitment_applications(guild_id, track_id, status, applicant_user_id)
            }
            Self::Postgres(store) => {
                store
                    .list_recruitment_applications(guild_id, track_id, status, applicant_user_id)
                    .await
            }
        }
    }

    pub async fn create_recruitment_application(
        &self,
        app: RecruitmentApplication,
    ) -> anyhow::Result<RecruitmentApplication> {
        match self {
            Self::Memory(store) => store.create_recruitment_application(app),
            Self::Postgres(store) => store.create_recruitment_application(app).await,
        }
    }

    pub async fn create_recruitment_application_checked(
        &self,
        app: RecruitmentApplication,
        max_active: u32,
    ) -> anyhow::Result<RecruitmentApplication> {
        match self {
            Self::Memory(store) => store.create_recruitment_application_checked(app, max_active),
            Self::Postgres(store) => {
                store
                    .create_recruitment_application_checked(app, max_active)
                    .await
            }
        }
    }

    pub async fn update_recruitment_application_transition(
        &self,
        params: TransitionApplicationParams<'_>,
    ) -> anyhow::Result<RecruitmentApplication> {
        match self {
            Self::Memory(store) => store.update_recruitment_application_transition(params),
            Self::Postgres(store) => {
                store
                    .update_recruitment_application_transition(params)
                    .await
            }
        }
    }

    pub async fn accept_recruitment_application_with_role_enqueue(
        &self,
        params: TransitionApplicationParams<'_>,
        target_role_id: Option<&str>,
    ) -> anyhow::Result<(RecruitmentApplication, Option<RecruitmentRoleFulfillment>)> {
        match self {
            Self::Memory(store) => {
                store.accept_recruitment_application_with_role_enqueue(params, target_role_id)
            }
            Self::Postgres(store) => {
                store
                    .accept_recruitment_application_with_role_enqueue(params, target_role_id)
                    .await
            }
        }
    }

    pub async fn cancel_pending_role_fulfillments_for_application(
        &self,
        application_id: Uuid,
    ) -> anyhow::Result<usize> {
        match self {
            Self::Memory(store) => {
                store.cancel_pending_role_fulfillments_for_application(application_id)
            }
            Self::Postgres(store) => {
                store
                    .cancel_pending_role_fulfillments_for_application(application_id)
                    .await
            }
        }
    }

    pub async fn count_active_user_applications(
        &self,
        guild_id: &str,
        user_id: &str,
        track_id: Uuid,
    ) -> anyhow::Result<u32> {
        match self {
            Self::Memory(store) => {
                store.count_active_user_applications(guild_id, user_id, track_id)
            }
            Self::Postgres(store) => {
                store
                    .count_active_user_applications(guild_id, user_id, track_id)
                    .await
            }
        }
    }

    pub async fn list_recruitment_reviews(
        &self,
        application_id: Uuid,
    ) -> anyhow::Result<Vec<RecruitmentReview>> {
        match self {
            Self::Memory(store) => store.list_recruitment_reviews(application_id),
            Self::Postgres(store) => store.list_recruitment_reviews(application_id).await,
        }
    }

    pub async fn list_recruitment_reviews_for_applications(
        &self,
        application_ids: &[Uuid],
    ) -> anyhow::Result<std::collections::HashMap<Uuid, Vec<RecruitmentReview>>> {
        match self {
            Self::Memory(store) => store.list_recruitment_reviews_for_applications(application_ids),
            Self::Postgres(store) => {
                store
                    .list_recruitment_reviews_for_applications(application_ids)
                    .await
            }
        }
    }

    pub async fn get_role_fulfillments_for_applications(
        &self,
        application_ids: &[Uuid],
    ) -> anyhow::Result<std::collections::HashMap<Uuid, RecruitmentRoleFulfillment>> {
        match self {
            Self::Memory(store) => store.get_role_fulfillments_for_applications(application_ids),
            Self::Postgres(store) => {
                store
                    .get_role_fulfillments_for_applications(application_ids)
                    .await
            }
        }
    }

    pub async fn upsert_recruitment_review(
        &self,
        review: RecruitmentReview,
    ) -> anyhow::Result<RecruitmentReview> {
        match self {
            Self::Memory(store) => store.upsert_recruitment_review(review),
            Self::Postgres(store) => store.upsert_recruitment_review(review).await,
        }
    }

    pub async fn get_role_fulfillment(
        &self,
        application_id: Uuid,
    ) -> anyhow::Result<Option<RecruitmentRoleFulfillment>> {
        match self {
            Self::Memory(store) => store.get_role_fulfillment(application_id),
            Self::Postgres(store) => store.get_role_fulfillment(application_id).await,
        }
    }

    pub async fn upsert_role_fulfillment(
        &self,
        fulfillment: RecruitmentRoleFulfillment,
    ) -> anyhow::Result<RecruitmentRoleFulfillment> {
        match self {
            Self::Memory(store) => store.upsert_role_fulfillment(fulfillment),
            Self::Postgres(store) => store.upsert_role_fulfillment(fulfillment).await,
        }
    }

    pub async fn list_pending_role_fulfillments(
        &self,
        guild_id: Option<&str>,
    ) -> anyhow::Result<Vec<RecruitmentRoleFulfillment>> {
        match self {
            Self::Memory(store) => store.list_pending_role_fulfillments(guild_id),
            Self::Postgres(store) => store.list_pending_role_fulfillments(guild_id).await,
        }
    }

    pub async fn get_help_forum_config(
        &self,
        guild_id: &str,
        forum_channel_id: &str,
    ) -> anyhow::Result<Option<HelpForumConfig>> {
        match self {
            Self::Memory(store) => store.get_help_forum_config(guild_id, forum_channel_id),
            Self::Postgres(store) => {
                store
                    .get_help_forum_config(guild_id, forum_channel_id)
                    .await
            }
        }
    }

    pub async fn list_help_forum_configs(
        &self,
        guild_id: &str,
    ) -> anyhow::Result<Vec<HelpForumConfig>> {
        match self {
            Self::Memory(store) => store.list_help_forum_configs(guild_id),
            Self::Postgres(store) => store.list_help_forum_configs(guild_id).await,
        }
    }

    pub async fn list_enabled_help_forum_guilds(&self) -> anyhow::Result<Vec<String>> {
        match self {
            Self::Memory(store) => store.list_enabled_help_forum_guilds(),
            Self::Postgres(store) => store.list_enabled_help_forum_guilds().await,
        }
    }

    pub async fn upsert_help_forum_config(
        &self,
        config: HelpForumConfig,
    ) -> anyhow::Result<HelpForumConfig> {
        match self {
            Self::Memory(store) => store.upsert_help_forum_config(config),
            Self::Postgres(store) => store.upsert_help_forum_config(config).await,
        }
    }

    pub async fn delete_help_forum_config(
        &self,
        guild_id: &str,
        forum_channel_id: &str,
    ) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => store.delete_help_forum_config(guild_id, forum_channel_id),
            Self::Postgres(store) => {
                store
                    .delete_help_forum_config(guild_id, forum_channel_id)
                    .await
            }
        }
    }

    pub async fn get_help_forum_session(
        &self,
        guild_id: &str,
        thread_id: &str,
    ) -> anyhow::Result<Option<HelpForumSession>> {
        match self {
            Self::Memory(store) => store.get_help_forum_session(guild_id, thread_id),
            Self::Postgres(store) => store.get_help_forum_session(guild_id, thread_id).await,
        }
    }

    pub async fn list_help_forum_sessions(
        &self,
        guild_id: &str,
        forum_channel_id: Option<&str>,
        status: Option<&str>,
    ) -> anyhow::Result<Vec<HelpForumSession>> {
        match self {
            Self::Memory(store) => {
                store.list_help_forum_sessions(guild_id, forum_channel_id, status)
            }
            Self::Postgres(store) => {
                store
                    .list_help_forum_sessions(guild_id, forum_channel_id, status)
                    .await
            }
        }
    }

    pub async fn create_help_forum_session(
        &self,
        session: HelpForumSession,
    ) -> anyhow::Result<HelpForumSession> {
        match self {
            Self::Memory(store) => store.create_help_forum_session(session),
            Self::Postgres(store) => store.create_help_forum_session(session).await,
        }
    }

    pub async fn record_help_forum_activity(
        &self,
        guild_id: &str,
        thread_id: &str,
        author_user_id: &str,
        is_helper: bool,
    ) -> anyhow::Result<Option<HelpForumSession>> {
        match self {
            Self::Memory(store) => {
                store.record_help_forum_activity(guild_id, thread_id, author_user_id, is_helper)
            }
            Self::Postgres(store) => {
                store
                    .record_help_forum_activity(guild_id, thread_id, author_user_id, is_helper)
                    .await
            }
        }
    }

    pub async fn close_help_forum_session(
        &self,
        guild_id: &str,
        thread_id: &str,
        new_status: &str,
        reason: Option<&str>,
        expected_generation: Option<i64>,
    ) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => store.close_help_forum_session(
                guild_id,
                thread_id,
                new_status,
                reason,
                expected_generation,
            ),
            Self::Postgres(store) => {
                store
                    .close_help_forum_session(
                        guild_id,
                        thread_id,
                        new_status,
                        reason,
                        expected_generation,
                    )
                    .await
            }
        }
    }

    pub async fn mark_help_forum_owner_left(
        &self,
        guild_id: &str,
        owner_user_id: &str,
    ) -> anyhow::Result<usize> {
        match self {
            Self::Memory(store) => store.mark_help_forum_owner_left(guild_id, owner_user_id),
            Self::Postgres(store) => {
                store
                    .mark_help_forum_owner_left(guild_id, owner_user_id)
                    .await
            }
        }
    }

    pub async fn get_help_forum_stats(
        &self,
        guild_id: &str,
        forum_channel_id: &str,
    ) -> anyhow::Result<HelpForumStats> {
        match self {
            Self::Memory(store) => store.get_help_forum_stats(guild_id, forum_channel_id),
            Self::Postgres(store) => store.get_help_forum_stats(guild_id, forum_channel_id).await,
        }
    }

    pub async fn upsert_member_snapshot(
        &self,
        params: UpsertMemberSnapshotParams<'_>,
    ) -> anyhow::Result<MemberSnapshot> {
        match self {
            Self::Memory(store) => store.upsert_member_snapshot(params),
            Self::Postgres(store) => store.upsert_member_snapshot(params).await,
        }
    }

    pub async fn remove_member_snapshot(
        &self,
        guild_id: &str,
        user_id: &str,
    ) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => store.remove_member_snapshot(guild_id, user_id),
            Self::Postgres(store) => store.remove_member_snapshot(guild_id, user_id).await,
        }
    }

    pub async fn search_members(
        &self,
        guild_id: &str,
        filter: &MemberSearchFilter,
    ) -> anyhow::Result<Vec<MemberSearchRow>> {
        match self {
            Self::Memory(store) => store.search_members(guild_id, filter),
            Self::Postgres(store) => store.search_members(guild_id, filter).await,
        }
    }

    pub async fn create_cleanup_plan(
        &self,
        guild_id: &str,
        channel_id: &str,
        actor_user_id: &str,
        message_ids: &[String],
        ttl_seconds: i64,
    ) -> anyhow::Result<CleanupPlan> {
        match self {
            Self::Memory(store) => store.create_cleanup_plan(
                guild_id,
                channel_id,
                actor_user_id,
                message_ids,
                ttl_seconds,
            ),
            Self::Postgres(store) => {
                store
                    .create_cleanup_plan(
                        guild_id,
                        channel_id,
                        actor_user_id,
                        message_ids,
                        ttl_seconds,
                    )
                    .await
            }
        }
    }

    pub async fn get_cleanup_plan(
        &self,
        guild_id: &str,
        plan_id: Uuid,
    ) -> anyhow::Result<Option<CleanupPlan>> {
        match self {
            Self::Memory(store) => store.get_cleanup_plan(guild_id, plan_id),
            Self::Postgres(store) => store.get_cleanup_plan(guild_id, plan_id).await,
        }
    }

    pub async fn consume_cleanup_plan(
        &self,
        guild_id: &str,
        plan_id: Uuid,
        actor_user_id: &str,
    ) -> anyhow::Result<Option<CleanupPlan>> {
        match self {
            Self::Memory(store) => store.consume_cleanup_plan(guild_id, plan_id, actor_user_id),
            Self::Postgres(store) => {
                store
                    .consume_cleanup_plan(guild_id, plan_id, actor_user_id)
                    .await
            }
        }
    }

    pub async fn list_companion_mappings(
        &self,
        guild_id: &str,
    ) -> anyhow::Result<Vec<CompanionChannelMapping>> {
        match self {
            Self::Memory(store) => store.list_companion_mappings(guild_id),
            Self::Postgres(store) => store.list_companion_mappings(guild_id).await,
        }
    }

    pub async fn upsert_companion_mapping(
        &self,
        guild_id: &str,
        voice_channel_id: &str,
        text_channel_id: &str,
        allow_send_messages: bool,
        allow_read_history: bool,
    ) -> anyhow::Result<CompanionChannelMapping> {
        match self {
            Self::Memory(store) => store.upsert_companion_mapping(
                guild_id,
                voice_channel_id,
                text_channel_id,
                allow_send_messages,
                allow_read_history,
            ),
            Self::Postgres(store) => {
                store
                    .upsert_companion_mapping(
                        guild_id,
                        voice_channel_id,
                        text_channel_id,
                        allow_send_messages,
                        allow_read_history,
                    )
                    .await
            }
        }
    }

    pub async fn batch_upsert_companion_mappings(
        &self,
        guild_id: &str,
        items: &[CompanionMappingItem],
    ) -> anyhow::Result<Vec<CompanionChannelMapping>> {
        match self {
            Self::Memory(store) => store.batch_upsert_companion_mappings(guild_id, items),
            Self::Postgres(store) => store.batch_upsert_companion_mappings(guild_id, items).await,
        }
    }

    pub async fn delete_companion_mapping(
        &self,
        guild_id: &str,
        mapping_id: Uuid,
    ) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => store.delete_companion_mapping(guild_id, mapping_id),
            Self::Postgres(store) => store.delete_companion_mapping(guild_id, mapping_id).await,
        }
    }

    pub async fn get_companion_mapping_by_voice(
        &self,
        guild_id: &str,
        voice_channel_id: &str,
    ) -> anyhow::Result<Option<CompanionChannelMapping>> {
        match self {
            Self::Memory(store) => store.get_companion_mapping_by_voice(guild_id, voice_channel_id),
            Self::Postgres(store) => {
                store
                    .get_companion_mapping_by_voice(guild_id, voice_channel_id)
                    .await
            }
        }
    }

    pub async fn record_companion_lease(
        &self,
        params: RecordCompanionLeaseParams<'_>,
    ) -> anyhow::Result<CompanionChannelLease> {
        match self {
            Self::Memory(store) => store.record_companion_lease(params),
            Self::Postgres(store) => store.record_companion_lease(params).await,
        }
    }

    pub async fn mark_companion_lease_revoke_pending(
        &self,
        guild_id: &str,
        text_channel_id: &str,
        user_id: &str,
    ) -> anyhow::Result<Option<CompanionChannelLease>> {
        match self {
            Self::Memory(store) => {
                store.mark_companion_lease_revoke_pending(guild_id, text_channel_id, user_id)
            }
            Self::Postgres(store) => {
                store
                    .mark_companion_lease_revoke_pending(guild_id, text_channel_id, user_id)
                    .await
            }
        }
    }

    pub async fn record_companion_lease_failure(
        &self,
        guild_id: &str,
        text_channel_id: &str,
        user_id: &str,
        error: &str,
    ) -> anyhow::Result<()> {
        match self {
            Self::Memory(store) => {
                store.record_companion_lease_failure(guild_id, text_channel_id, user_id, error)
            }
            Self::Postgres(store) => {
                store
                    .record_companion_lease_failure(guild_id, text_channel_id, user_id, error)
                    .await
            }
        }
    }

    pub async fn get_companion_lease(
        &self,
        guild_id: &str,
        text_channel_id: &str,
        user_id: &str,
    ) -> anyhow::Result<Option<CompanionChannelLease>> {
        match self {
            Self::Memory(store) => store.get_companion_lease(guild_id, text_channel_id, user_id),
            Self::Postgres(store) => {
                store
                    .get_companion_lease(guild_id, text_channel_id, user_id)
                    .await
            }
        }
    }

    pub async fn delete_companion_lease(
        &self,
        guild_id: &str,
        text_channel_id: &str,
        user_id: &str,
    ) -> anyhow::Result<Option<CompanionChannelLease>> {
        match self {
            Self::Memory(store) => store.delete_companion_lease(guild_id, text_channel_id, user_id),
            Self::Postgres(store) => {
                store
                    .delete_companion_lease(guild_id, text_channel_id, user_id)
                    .await
            }
        }
    }

    pub async fn list_active_companion_leases(
        &self,
        guild_id: &str,
    ) -> anyhow::Result<Vec<CompanionChannelLease>> {
        match self {
            Self::Memory(store) => store.list_active_companion_leases(guild_id),
            Self::Postgres(store) => store.list_active_companion_leases(guild_id).await,
        }
    }

    pub async fn list_pending_revoke_companion_leases(
        &self,
        guild_id: &str,
    ) -> anyhow::Result<Vec<CompanionChannelLease>> {
        match self {
            Self::Memory(store) => store.list_pending_revoke_companion_leases(guild_id),
            Self::Postgres(store) => store.list_pending_revoke_companion_leases(guild_id).await,
        }
    }

    pub async fn list_member_companion_leases(
        &self,
        guild_id: &str,
        user_id: &str,
    ) -> anyhow::Result<Vec<CompanionChannelLease>> {
        match self {
            Self::Memory(store) => store.list_member_companion_leases(guild_id, user_id),
            Self::Postgres(store) => store.list_member_companion_leases(guild_id, user_id).await,
        }
    }

    pub async fn archive_progression_season(
        &self,

        guild_id: &str,

        name: &str,
    ) -> anyhow::Result<ProgressionSeason> {
        match self {
            Self::Memory(store) => Ok(store.archive_progression_season(guild_id, name)),

            Self::Postgres(store) => store.archive_progression_season(guild_id, name).await,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn create_scheduled_event(
        &self,

        guild_id: &str,

        title: &str,

        description: &str,

        start_time: Timestamp,

        end_time: Option<Timestamp>,

        timezone: &str,

        max_participants: Option<i32>,
    ) -> anyhow::Result<ScheduledEvent> {
        if let Some(end) = end_time {
            anyhow::ensure!(end > start_time, "end_time must be later than start_time");
        }
        match self {
            Self::Memory(store) => store.create_scheduled_event(
                guild_id,
                title,
                description,
                start_time,
                end_time,
                timezone,
                max_participants,
            ),

            Self::Postgres(store) => {
                store
                    .create_scheduled_event(
                        guild_id,
                        title,
                        description,
                        start_time,
                        end_time,
                        timezone,
                        max_participants,
                    )
                    .await
            }
        }
    }

    pub async fn list_scheduled_events(
        &self,

        guild_id: &str,
    ) -> anyhow::Result<Vec<ScheduledEvent>> {
        match self {
            Self::Memory(store) => Ok(store.list_scheduled_events(guild_id)),

            Self::Postgres(store) => store.list_scheduled_events(guild_id).await,
        }
    }

    pub async fn list_scheduled_events_page(
        &self,
        guild_id: &str,
        limit: usize,
        cursor: Option<(&Timestamp, &Uuid)>,
    ) -> anyhow::Result<ScheduledEventsPage> {
        match self {
            Self::Memory(store) => store.list_scheduled_events_page(guild_id, limit, cursor),
            Self::Postgres(store) => {
                store
                    .list_scheduled_events_page(guild_id, limit, cursor)
                    .await
            }
        }
    }

    pub async fn delete_scheduled_event(
        &self,
        guild_id: &str,
        event_id: Uuid,
    ) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => store.delete_scheduled_event(guild_id, event_id),
            Self::Postgres(store) => store.delete_scheduled_event(guild_id, event_id).await,
        }
    }

    pub fn set_scheduled_events_quota_for_test(&self, quota: Option<usize>) {
        if let Self::Memory(store) = self {
            store.set_scheduled_events_quota_for_test(quota);
        }
    }

    pub async fn get_scheduled_event(
        &self,

        event_id: Uuid,
    ) -> anyhow::Result<Option<ScheduledEvent>> {
        match self {
            Self::Memory(store) => Ok(store.get_scheduled_event(event_id)),

            Self::Postgres(store) => store.get_scheduled_event(event_id).await,
        }
    }

    pub async fn join_event_roster(
        &self,

        event_id: Uuid,

        user_id: &str,
    ) -> anyhow::Result<EventRoster> {
        match self {
            Self::Memory(store) => store.join_event_roster(event_id, user_id),

            Self::Postgres(store) => store.join_event_roster(event_id, user_id).await,
        }
    }

    pub async fn leave_event_roster(
        &self,

        event_id: Uuid,

        user_id: &str,
    ) -> anyhow::Result<Option<String>> {
        match self {
            Self::Memory(store) => Ok(store.leave_event_roster(event_id, user_id)),

            Self::Postgres(store) => store.leave_event_roster(event_id, user_id).await,
        }
    }

    pub async fn get_event_rosters(&self, event_id: Uuid) -> anyhow::Result<Vec<EventRoster>> {
        match self {
            Self::Memory(store) => Ok(store.get_event_rosters(event_id)),

            Self::Postgres(store) => store.get_event_rosters(event_id).await,
        }
    }

    pub async fn get_event_voice_queue_config(
        &self,
        event_id: Uuid,
    ) -> anyhow::Result<Option<EventVoiceQueueConfig>> {
        match self {
            Self::Memory(store) => Ok(store.get_event_voice_queue_config(event_id)),
            Self::Postgres(store) => store.get_event_voice_queue_config(event_id).await,
        }
    }

    pub async fn set_event_voice_queue_config(
        &self,
        config: EventVoiceQueueConfig,
        actor_id: Option<&str>,
    ) -> anyhow::Result<EventVoiceQueueConfig> {
        match self {
            Self::Memory(store) => store.set_event_voice_queue_config(config, actor_id),
            Self::Postgres(store) => store.set_event_voice_queue_config(config, actor_id).await,
        }
    }

    pub async fn get_event_voice_member_state(
        &self,
        event_id: Uuid,
        user_id: &str,
    ) -> anyhow::Result<Option<EventVoiceMemberState>> {
        match self {
            Self::Memory(store) => Ok(store.get_event_voice_member_state(event_id, user_id)),
            Self::Postgres(store) => store.get_event_voice_member_state(event_id, user_id).await,
        }
    }

    pub async fn set_event_voice_member_ready(
        &self,
        event_id: Uuid,
        user_id: &str,
        consent_auto_move: bool,
    ) -> anyhow::Result<(EventVoiceMemberState, Option<EventVoiceOutboxJob>)> {
        match self {
            Self::Memory(store) => {
                store.set_event_voice_member_ready(event_id, user_id, consent_auto_move)
            }
            Self::Postgres(store) => {
                store
                    .set_event_voice_member_ready(event_id, user_id, consent_auto_move)
                    .await
            }
        }
    }

    pub async fn cancel_event_voice_member_ready(
        &self,
        event_id: Uuid,
        user_id: &str,
    ) -> anyhow::Result<EventVoiceMemberState> {
        match self {
            Self::Memory(store) => store.cancel_event_voice_member_ready(event_id, user_id),
            Self::Postgres(store) => {
                store
                    .cancel_event_voice_member_ready(event_id, user_id)
                    .await
            }
        }
    }

    pub async fn list_event_voice_roster_states(
        &self,
        event_id: Uuid,
    ) -> anyhow::Result<Vec<EventVoiceQueueRosterEntry>> {
        match self {
            Self::Memory(store) => store.list_event_voice_roster_states(event_id),
            Self::Postgres(store) => store.list_event_voice_roster_states(event_id).await,
        }
    }

    pub async fn claim_event_voice_outbox_job(
        &self,
        worker_id: &str,
        lease_duration: SignedDuration,
    ) -> anyhow::Result<Option<EventVoiceOutboxJob>> {
        match self {
            Self::Memory(store) => store.claim_event_voice_outbox_job(worker_id, lease_duration),
            Self::Postgres(store) => {
                store
                    .claim_event_voice_outbox_job(worker_id, lease_duration)
                    .await
            }
        }
    }

    pub async fn complete_event_voice_outbox_job(
        &self,
        job_id: Uuid,
        lease_owner: &str,
    ) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => store.complete_event_voice_outbox_job(job_id, lease_owner),
            Self::Postgres(store) => {
                store
                    .complete_event_voice_outbox_job(job_id, lease_owner)
                    .await
            }
        }
    }

    pub async fn fail_event_voice_outbox_job(
        &self,
        job_id: Uuid,
        lease_owner: &str,
        error: &str,
        retry_delay: Option<SignedDuration>,
    ) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => {
                store.fail_event_voice_outbox_job(job_id, lease_owner, error, retry_delay)
            }
            Self::Postgres(store) => {
                store
                    .fail_event_voice_outbox_job(job_id, lease_owner, error, retry_delay)
                    .await
            }
        }
    }

    pub async fn cancel_event_voice_outbox_job(
        &self,
        job_id: Uuid,
        lease_owner: &str,
        reason: &str,
    ) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => store.cancel_event_voice_outbox_job(job_id, lease_owner, reason),
            Self::Postgres(store) => {
                store
                    .cancel_event_voice_outbox_job(job_id, lease_owner, reason)
                    .await
            }
        }
    }

    pub async fn create_tournament(
        &self,

        guild_id: &str,

        name: &str,

        teams: &[String],
    ) -> anyhow::Result<Tournament> {
        match self {
            Self::Memory(store) => Ok(store.create_tournament(guild_id, name, teams)),

            Self::Postgres(store) => store.create_tournament(guild_id, name, teams).await,
        }
    }

    pub async fn advance_tournament_match(
        &self,
        guild_id: &str,
        tournament_id: Uuid,
        match_idx: usize,
        winner: &str,
    ) -> anyhow::Result<Tournament> {
        match self {
            Self::Memory(store) => {
                store.advance_tournament_match(guild_id, tournament_id, match_idx, winner)
            }
            Self::Postgres(store) => {
                store
                    .advance_tournament_match(guild_id, tournament_id, match_idx, winner)
                    .await
            }
        }
    }

    pub async fn record_invite(
        &self,

        guild_id: &str,

        code: &str,

        inviter_id: &str,

        campaign_tag: Option<&str>,
    ) -> anyhow::Result<InviteTracking> {
        match self {
            Self::Memory(store) => {
                Ok(store.record_invite(guild_id, code, inviter_id, campaign_tag))
            }

            Self::Postgres(store) => {
                store
                    .record_invite(guild_id, code, inviter_id, campaign_tag)
                    .await
            }
        }
    }

    pub async fn list_invites(&self, guild_id: &str) -> anyhow::Result<Vec<InviteTracking>> {
        match self {
            Self::Memory(store) => Ok(store.list_invites(guild_id)),

            Self::Postgres(store) => store.list_invites(guild_id).await,
        }
    }

    pub async fn register_dynamic_voice_room(
        &self,

        channel_id: &str,

        guild_id: &str,

        owner_id: &str,
    ) -> anyhow::Result<DynamicVoiceRoom> {
        match self {
            Self::Memory(store) => {
                Ok(store.register_dynamic_voice_room(channel_id, guild_id, owner_id))
            }

            Self::Postgres(store) => {
                store
                    .register_dynamic_voice_room(channel_id, guild_id, owner_id)
                    .await
            }
        }
    }

    pub async fn update_dynamic_voice_empty_state(
        &self,
        guild_id: &str,
        channel_id: &str,
        is_empty: bool,
    ) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => {
                Ok(store.update_dynamic_voice_empty_state(guild_id, channel_id, is_empty))
            }
            Self::Postgres(store) => {
                store
                    .update_dynamic_voice_empty_state(guild_id, channel_id, is_empty)
                    .await
            }
        }
    }

    pub async fn get_stale_dynamic_voice_rooms(
        &self,

        threshold_seconds: i64,
    ) -> anyhow::Result<Vec<DynamicVoiceRoom>> {
        match self {
            Self::Memory(store) => Ok(store.get_stale_dynamic_voice_rooms(threshold_seconds)),

            Self::Postgres(store) => store.get_stale_dynamic_voice_rooms(threshold_seconds).await,
        }
    }

    pub async fn remove_dynamic_voice_room(&self, channel_id: &str) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => Ok(store.remove_dynamic_voice_room(channel_id)),

            Self::Postgres(store) => store.remove_dynamic_voice_room(channel_id).await,
        }
    }

    pub async fn cleanup_stale_dynamic_voice_rooms(
        &self,
        guild_id: &str,
        threshold_seconds: i64,
    ) -> anyhow::Result<Vec<String>> {
        match self {
            Self::Memory(store) => {
                Ok(store.cleanup_stale_dynamic_voice_rooms(guild_id, threshold_seconds))
            }
            Self::Postgres(store) => {
                store
                    .cleanup_stale_dynamic_voice_rooms(guild_id, threshold_seconds)
                    .await
            }
        }
    }

    pub async fn get_dynamic_voice_room(
        &self,
        channel_id: &str,
    ) -> anyhow::Result<Option<DynamicVoiceRoom>> {
        match self {
            Self::Memory(store) => Ok(store.get_dynamic_voice_room(channel_id)),
            Self::Postgres(store) => store.get_dynamic_voice_room(channel_id).await,
        }
    }

    pub async fn set_dynamic_voice_empty_since(
        &self,
        channel_id: &str,
        empty_since: Option<Timestamp>,
    ) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => Ok(store.set_dynamic_voice_empty_since(channel_id, empty_since)),
            Self::Postgres(store) => {
                store
                    .set_dynamic_voice_empty_since(channel_id, empty_since)
                    .await
            }
        }
    }

    pub async fn create_feed_subscription(
        &self,

        guild_id: &str,

        channel_id: &str,

        feed_type: &str,

        url_or_target: &str,
    ) -> anyhow::Result<FeedSubscription> {
        match self {
            Self::Memory(store) => {
                Ok(store.create_feed_subscription(guild_id, channel_id, feed_type, url_or_target))
            }

            Self::Postgres(store) => {
                store
                    .create_feed_subscription(guild_id, channel_id, feed_type, url_or_target)
                    .await
            }
        }
    }

    pub async fn list_feed_subscriptions(
        &self,

        guild_id: &str,
    ) -> anyhow::Result<Vec<FeedSubscription>> {
        match self {
            Self::Memory(store) => Ok(store.list_feed_subscriptions(guild_id)),

            Self::Postgres(store) => store.list_feed_subscriptions(guild_id).await,
        }
    }

    pub async fn update_feed_watermark(
        &self,

        subscription_id: Uuid,

        watermark: &str,
    ) -> anyhow::Result<()> {
        match self {
            Self::Memory(store) => {
                store.update_feed_watermark(subscription_id, watermark);

                Ok(())
            }

            Self::Postgres(store) => {
                store
                    .update_feed_watermark(subscription_id, watermark)
                    .await
            }
        }
    }

    pub async fn create_game_link(
        &self,

        guild_id: &str,

        user_id: &str,

        platform: &str,

        platform_account_id: &str,

        code: Option<&str>,
    ) -> anyhow::Result<GameAccountLink> {
        match self {
            Self::Memory(store) => {
                Ok(store.create_game_link(guild_id, user_id, platform, platform_account_id, code))
            }

            Self::Postgres(store) => {
                store
                    .create_game_link(guild_id, user_id, platform, platform_account_id, code)
                    .await
            }
        }
    }

    pub async fn verify_game_link(
        &self,

        guild_id: &str,

        user_id: &str,

        platform: &str,

        code: &str,
    ) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => Ok(store.verify_game_link(guild_id, user_id, platform, code)),

            Self::Postgres(store) => {
                store
                    .verify_game_link(guild_id, user_id, platform, code)
                    .await
            }
        }
    }

    pub async fn get_game_links(
        &self,

        guild_id: &str,

        user_id: &str,
    ) -> anyhow::Result<Vec<GameAccountLink>> {
        match self {
            Self::Memory(store) => Ok(store.get_game_links(guild_id, user_id)),

            Self::Postgres(store) => store.get_game_links(guild_id, user_id).await,
        }
    }

    pub async fn get_or_create_counting_game(
        &self,

        guild_id: &str,

        channel_id: &str,
    ) -> anyhow::Result<CountingGame> {
        match self {
            Self::Memory(store) => Ok(store.get_or_create_counting_game(guild_id, channel_id)),

            Self::Postgres(store) => {
                store
                    .get_or_create_counting_game(guild_id, channel_id)
                    .await
            }
        }
    }

    pub async fn submit_count(
        &self,

        guild_id: &str,

        channel_id: &str,

        user_id: &str,

        count: i64,
    ) -> anyhow::Result<(bool, CountingGame)> {
        match self {
            Self::Memory(store) => Ok(store.submit_count(guild_id, channel_id, user_id, count)),

            Self::Postgres(store) => {
                store
                    .submit_count(guild_id, channel_id, user_id, count)
                    .await
            }
        }
    }

    pub async fn list_user_cards(
        &self,

        guild_id: &str,

        user_id: &str,
    ) -> anyhow::Result<Vec<CardCollection>> {
        match self {
            Self::Memory(store) => Ok(store.list_user_cards(guild_id, user_id)),

            Self::Postgres(store) => store.list_user_cards(guild_id, user_id).await,
        }
    }

    pub async fn grant_user_card(
        &self,

        guild_id: &str,

        user_id: &str,

        card_id: &str,

        card_name: &str,

        rarity: &str,
    ) -> anyhow::Result<CardCollection> {
        match self {
            Self::Memory(store) => {
                Ok(store.grant_user_card(guild_id, user_id, card_id, card_name, rarity))
            }

            Self::Postgres(store) => {
                store
                    .grant_user_card(guild_id, user_id, card_id, card_name, rarity)
                    .await
            }
        }
    }

    pub async fn propose_card_trade(
        &self,

        guild_id: &str,

        initiator_id: &str,

        initiator_card_id: Uuid,

        target_id: &str,

        target_card_id: Uuid,
    ) -> anyhow::Result<CardTrade> {
        anyhow::ensure!(
            initiator_card_id != target_card_id,
            "cannot trade a card for itself"
        );

        match self {
            Self::Memory(store) => store.propose_card_trade(
                guild_id,
                initiator_id,
                initiator_card_id,
                target_id,
                target_card_id,
            ),

            Self::Postgres(store) => {
                store
                    .propose_card_trade(
                        guild_id,
                        initiator_id,
                        initiator_card_id,
                        target_id,
                        target_card_id,
                    )
                    .await
            }
        }
    }

    pub async fn accept_card_trade(
        &self,

        guild_id: &str,

        trade_id: Uuid,

        target_id: &str,
    ) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => store.accept_card_trade(guild_id, trade_id, target_id),

            Self::Postgres(store) => store.accept_card_trade(guild_id, trade_id, target_id).await,
        }
    }

    pub async fn create_tupper_profile(
        &self,

        guild_id: &str,

        user_id: &str,

        name: &str,

        avatar_url: Option<&str>,

        prefix_or_brackets: &str,
    ) -> Result<TupperProfile, TupperError> {
        match self {
            Self::Memory(store) => {
                store.create_tupper_profile(guild_id, user_id, name, avatar_url, prefix_or_brackets)
            }

            Self::Postgres(store) => {
                store
                    .create_tupper_profile(guild_id, user_id, name, avatar_url, prefix_or_brackets)
                    .await
            }
        }
    }

    pub async fn list_tupper_profiles(
        &self,

        guild_id: &str,

        user_id: &str,
    ) -> anyhow::Result<Vec<TupperProfile>> {
        match self {
            Self::Memory(store) => Ok(store.list_tupper_profiles(guild_id, user_id)),

            Self::Postgres(store) => store.list_tupper_profiles(guild_id, user_id).await,
        }
    }

    pub async fn create_faq_entry(
        &self,

        guild_id: &str,

        question: &str,

        answer: &str,

        aliases: &[String],

        category: &str,
    ) -> anyhow::Result<FaqEntry> {
        match self {
            Self::Memory(store) => {
                Ok(store.create_faq_entry(guild_id, question, answer, aliases, category))
            }

            Self::Postgres(store) => {
                store
                    .create_faq_entry(guild_id, question, answer, aliases, category)
                    .await
            }
        }
    }

    pub async fn list_faq_entries(
        &self,
        guild_id: &str,
        query: Option<&str>,
        limit: usize,
        offset: usize,
    ) -> anyhow::Result<Vec<FaqEntry>> {
        match self {
            Self::Memory(store) => Ok(store.list_faq_entries(guild_id, query, limit, offset)),

            Self::Postgres(store) => store.list_faq_entries(guild_id, query, limit, offset).await,
        }
    }

    pub async fn delete_faq_entry(&self, guild_id: &str, faq_id: Uuid) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => Ok(store.delete_faq_entry(guild_id, faq_id)),

            Self::Postgres(store) => store.delete_faq_entry(guild_id, faq_id).await,
        }
    }

    // ==========================================

    // Phase 4: Integrations & Extensibility (#92-#107)

    // ==========================================

    pub async fn upsert_integration_connection(
        &self,

        conn: IntegrationConnection,
    ) -> anyhow::Result<IntegrationConnection> {
        match self {
            Self::Memory(store) => Ok(store.upsert_integration_connection(conn)),

            Self::Postgres(store) => store.upsert_integration_connection(conn).await,
        }
    }

    pub async fn get_integration_connection(
        &self,

        guild_id: &str,

        provider: &str,
    ) -> anyhow::Result<Option<IntegrationConnection>> {
        match self {
            Self::Memory(store) => Ok(store.get_integration_connection(guild_id, provider)),

            Self::Postgres(store) => store.get_integration_connection(guild_id, provider).await,
        }
    }

    pub async fn list_integration_connections(
        &self,

        guild_id: &str,
    ) -> anyhow::Result<Vec<IntegrationConnection>> {
        match self {
            Self::Memory(store) => Ok(store.list_integration_connections(guild_id)),

            Self::Postgres(store) => store.list_integration_connections(guild_id).await,
        }
    }

    pub async fn delete_integration_connection(
        &self,

        guild_id: &str,

        provider: &str,
    ) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => Ok(store.delete_integration_connection(guild_id, provider)),

            Self::Postgres(store) => {
                store
                    .delete_integration_connection(guild_id, provider)
                    .await
            }
        }
    }

    pub async fn create_webhook_subscription(
        &self,

        sub: IntegrationWebhookSubscription,
    ) -> anyhow::Result<IntegrationWebhookSubscription> {
        match self {
            Self::Memory(store) => Ok(store.create_webhook_subscription(sub)),

            Self::Postgres(store) => store.create_webhook_subscription(sub).await,
        }
    }

    pub async fn list_webhook_subscriptions(
        &self,

        guild_id: &str,

        provider: Option<&str>,
    ) -> anyhow::Result<Vec<IntegrationWebhookSubscription>> {
        match self {
            Self::Memory(store) => Ok(store.list_webhook_subscriptions(guild_id, provider)),

            Self::Postgres(store) => store.list_webhook_subscriptions(guild_id, provider).await,
        }
    }

    pub async fn delete_webhook_subscription(&self, id: Uuid) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => Ok(store.delete_webhook_subscription(id)),

            Self::Postgres(store) => store.delete_webhook_subscription(id).await,
        }
    }

    pub async fn check_and_record_event_dedupe(
        &self,

        provider: &str,

        event_id: &str,
    ) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => Ok(store.check_and_record_event_dedupe(provider, event_id)),

            Self::Postgres(store) => {
                store
                    .check_and_record_event_dedupe(provider, event_id)
                    .await
            }
        }
    }

    pub async fn record_event_dedupe_with_timestamp(
        &self,
        provider: &str,
        event_id: &str,
        processed_at: Timestamp,
    ) -> anyhow::Result<()> {
        match self {
            Self::Memory(store) => {
                store.record_event_dedupe_with_timestamp(provider, event_id, processed_at);
                Ok(())
            }
            Self::Postgres(store) => {
                store
                    .record_event_dedupe_with_timestamp(provider, event_id, processed_at)
                    .await
            }
        }
    }

    pub async fn record_delivery_log(
        &self,

        log: IntegrationDeliveryLog,
    ) -> anyhow::Result<IntegrationDeliveryLog> {
        match self {
            Self::Memory(store) => Ok(store.record_delivery_log(log)),

            Self::Postgres(store) => store.record_delivery_log(log).await,
        }
    }

    pub async fn list_delivery_logs(
        &self,
        guild_id: &str,
        provider: Option<&str>,
        limit: Option<usize>,
        before_created_at: Option<Timestamp>,
        before_id: Option<uuid::Uuid>,
    ) -> anyhow::Result<Vec<IntegrationDeliveryLog>> {
        match self {
            Self::Memory(store) => Ok(store.list_delivery_logs(
                guild_id,
                provider,
                limit,
                before_created_at,
                before_id,
            )),
            Self::Postgres(store) => {
                store
                    .list_delivery_logs(guild_id, provider, limit, before_created_at, before_id)
                    .await
            }
        }
    }

    pub async fn prune_event_dedupes(
        &self,
        before: Timestamp,
        limit: usize,
    ) -> anyhow::Result<u64> {
        match self {
            Self::Memory(store) => Ok(store.prune_event_dedupes(before, limit)),
            Self::Postgres(store) => store.prune_event_dedupes(before, limit).await,
        }
    }

    pub async fn prune_delivery_logs(
        &self,
        before: Timestamp,
        limit: usize,
    ) -> anyhow::Result<u64> {
        match self {
            Self::Memory(store) => Ok(store.prune_delivery_logs(before, limit)),
            Self::Postgres(store) => store.prune_delivery_logs(before, limit).await,
        }
    }

    pub async fn backfill_encrypt_integration_credentials(
        &self,
        batch_size: usize,
    ) -> anyhow::Result<usize> {
        match self {
            Self::Memory(_) => Ok(0),
            Self::Postgres(store) => {
                store
                    .backfill_encrypt_integration_credentials(batch_size)
                    .await
            }
        }
    }

    // Agent 04 (#93): Unified Identity

    pub async fn link_account(&self, link: LinkedAccount) -> anyhow::Result<LinkedAccount> {
        match self {
            Self::Memory(store) => store.link_account(link),

            Self::Postgres(store) => store.link_account(link).await,
        }
    }

    pub async fn save_self_reported_account(&self, link: LinkedAccount) -> anyhow::Result<bool> {
        anyhow::ensure!(link.is_self_reported(), "Expected a self-reported profile");
        match self {
            Self::Memory(store) => store.save_self_reported_account(link),
            Self::Postgres(store) => store.save_self_reported_account(link).await,
        }
    }

    pub async fn remove_self_reported_account(
        &self,
        guild_id: &str,
        user_id: &str,
        provider: &str,
    ) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => {
                Ok(store.remove_self_reported_account(guild_id, user_id, provider))
            }
            Self::Postgres(store) => {
                store
                    .remove_self_reported_account(guild_id, user_id, provider)
                    .await
            }
        }
    }

    pub async fn get_linked_account(
        &self,

        guild_id: &str,

        user_id: &str,

        provider: &str,
    ) -> anyhow::Result<Option<LinkedAccount>> {
        match self {
            Self::Memory(store) => Ok(store.get_linked_account(guild_id, user_id, provider)),

            Self::Postgres(store) => store.get_linked_account(guild_id, user_id, provider).await,
        }
    }

    pub async fn list_linked_accounts(
        &self,

        guild_id: &str,

        user_id: &str,
    ) -> anyhow::Result<Vec<LinkedAccount>> {
        match self {
            Self::Memory(store) => Ok(store.list_linked_accounts(guild_id, user_id)),

            Self::Postgres(store) => store.list_linked_accounts(guild_id, user_id).await,
        }
    }

    pub async fn unlink_account(
        &self,

        guild_id: &str,

        user_id: &str,

        provider: &str,
    ) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => Ok(store.unlink_account(guild_id, user_id, provider)),

            Self::Postgres(store) => store.unlink_account(guild_id, user_id, provider).await,
        }
    }

    // Agent 05 (#94) & Agent 15 (#104): Steam & Gaming Hub LFG

    pub async fn create_steam_lfg_post(&self, post: SteamLfgPost) -> anyhow::Result<SteamLfgPost> {
        match self {
            Self::Memory(store) => store.create_steam_lfg_post(post),

            Self::Postgres(store) => store.create_steam_lfg_post(post).await,
        }
    }

    pub async fn list_steam_lfg_posts(
        &self,

        guild_id: &str,

        game_id: Option<&str>,
    ) -> anyhow::Result<Vec<SteamLfgPost>> {
        match self {
            Self::Memory(store) => Ok(store.list_steam_lfg_posts(guild_id, game_id)),

            Self::Postgres(store) => store.list_steam_lfg_posts(guild_id, game_id).await,
        }
    }

    pub async fn join_steam_lfg_post(
        &self,

        guild_id: &str,

        id: Uuid,

        user_id: &str,
    ) -> anyhow::Result<SteamLfgPost> {
        match self {
            Self::Memory(store) => store.join_steam_lfg_post(guild_id, id, user_id),

            Self::Postgres(store) => store.join_steam_lfg_post(guild_id, id, user_id).await,
        }
    }

    pub async fn count_active_steam_lfg_posts(
        &self,
        guild_id: &str,
        author_id: &str,
    ) -> anyhow::Result<usize> {
        match self {
            Self::Memory(store) => Ok(store.count_active_steam_lfg_posts(guild_id, author_id)),
            Self::Postgres(store) => {
                store
                    .count_active_steam_lfg_posts(guild_id, author_id)
                    .await
            }
        }
    }

    pub async fn count_active_steam_lfg_posts_guild(
        &self,
        guild_id: &str,
    ) -> anyhow::Result<usize> {
        match self {
            Self::Memory(store) => Ok(store.count_active_steam_lfg_posts_guild(guild_id)),
            Self::Postgres(store) => store.count_active_steam_lfg_posts_guild(guild_id).await,
        }
    }

    pub async fn prune_steam_lfg_posts(&self, cutoff: Timestamp) -> anyhow::Result<u64> {
        match self {
            Self::Memory(store) => Ok(store.prune_steam_lfg_posts(cutoff)),
            Self::Postgres(store) => store.prune_steam_lfg_posts(cutoff).await,
        }
    }

    // Agent 06 (#95): GitHub DevOps

    pub async fn upsert_github_devops_mapping(
        &self,

        mapping: GitHubDevopsMapping,
    ) -> anyhow::Result<GitHubDevopsMapping> {
        match self {
            Self::Memory(store) => Ok(store.upsert_github_devops_mapping(mapping)),

            Self::Postgres(store) => store.upsert_github_devops_mapping(mapping).await,
        }
    }

    pub async fn get_github_devops_mapping(
        &self,

        guild_id: &str,

        repo: &str,

        number: i32,
    ) -> anyhow::Result<Option<GitHubDevopsMapping>> {
        match self {
            Self::Memory(store) => Ok(store.get_github_devops_mapping(guild_id, repo, number)),

            Self::Postgres(store) => {
                store
                    .get_github_devops_mapping(guild_id, repo, number)
                    .await
            }
        }
    }

    // Agent 07 (#96): Twitch Extended

    pub async fn upsert_twitch_subscription(
        &self,

        sub: TwitchStreamSubscription,
    ) -> anyhow::Result<TwitchStreamSubscription> {
        match self {
            Self::Memory(store) => Ok(store.upsert_twitch_subscription(sub)),

            Self::Postgres(store) => store.upsert_twitch_subscription(sub).await,
        }
    }

    pub async fn get_twitch_subscription(
        &self,

        guild_id: &str,

        streamer: &str,
    ) -> anyhow::Result<Option<TwitchStreamSubscription>> {
        match self {
            Self::Memory(store) => Ok(store.get_twitch_subscription(guild_id, streamer)),

            Self::Postgres(store) => store.get_twitch_subscription(guild_id, streamer).await,
        }
    }

    // Agent 08 (#97): Kick Integration

    pub async fn upsert_kick_subscription(
        &self,

        sub: KickStreamSubscription,
    ) -> anyhow::Result<KickStreamSubscription> {
        match self {
            Self::Memory(store) => Ok(store.upsert_kick_subscription(sub)),

            Self::Postgres(store) => store.upsert_kick_subscription(sub).await,
        }
    }

    pub async fn get_kick_subscription(
        &self,

        guild_id: &str,

        slug: &str,
    ) -> anyhow::Result<Option<KickStreamSubscription>> {
        match self {
            Self::Memory(store) => Ok(store.get_kick_subscription(guild_id, slug)),

            Self::Postgres(store) => store.get_kick_subscription(guild_id, slug).await,
        }
    }

    // Agent 09 (#98): YouTube Extended

    pub async fn upsert_youtube_subscription(
        &self,

        sub: YouTubeChannelSubscription,
    ) -> anyhow::Result<YouTubeChannelSubscription> {
        match self {
            Self::Memory(store) => Ok(store.upsert_youtube_subscription(sub)),

            Self::Postgres(store) => store.upsert_youtube_subscription(sub).await,
        }
    }

    pub async fn get_youtube_subscription(
        &self,

        guild_id: &str,

        channel_id: &str,
    ) -> anyhow::Result<Option<YouTubeChannelSubscription>> {
        match self {
            Self::Memory(store) => Ok(store.get_youtube_subscription(guild_id, channel_id)),

            Self::Postgres(store) => store.get_youtube_subscription(guild_id, channel_id).await,
        }
    }

    // Agent 10 (#99): Telegram Bridge

    pub async fn create_telegram_bridge(
        &self,

        bridge: TelegramBridge,
    ) -> anyhow::Result<TelegramBridge> {
        match self {
            Self::Memory(store) => Ok(store.create_telegram_bridge(bridge)),

            Self::Postgres(store) => store.create_telegram_bridge(bridge).await,
        }
    }

    pub async fn get_telegram_bridge(
        &self,

        guild_id: &str,

        channel_id: &str,
    ) -> anyhow::Result<Option<TelegramBridge>> {
        match self {
            Self::Memory(store) => Ok(store.get_telegram_bridge(guild_id, channel_id)),

            Self::Postgres(store) => store.get_telegram_bridge(guild_id, channel_id).await,
        }
    }

    pub async fn list_telegram_bridges(
        &self,

        guild_id: &str,
    ) -> anyhow::Result<Vec<TelegramBridge>> {
        match self {
            Self::Memory(store) => Ok(store.list_telegram_bridges(guild_id)),

            Self::Postgres(store) => store.list_telegram_bridges(guild_id).await,
        }
    }

    pub async fn record_telegram_message_mapping(
        &self,

        mapping: TelegramMessageMapping,
    ) -> anyhow::Result<TelegramMessageMapping> {
        match self {
            Self::Memory(store) => store.record_telegram_message_mapping(mapping),

            Self::Postgres(store) => store.record_telegram_message_mapping(mapping).await,
        }
    }

    pub async fn get_telegram_message_mapping(
        &self,

        bridge_id: Uuid,

        msg_id: &str,

        direction: &str,
    ) -> anyhow::Result<Option<TelegramMessageMapping>> {
        match self {
            Self::Memory(store) => {
                Ok(store.get_telegram_message_mapping(bridge_id, msg_id, direction))
            }

            Self::Postgres(store) => {
                store
                    .get_telegram_message_mapping(bridge_id, msg_id, direction)
                    .await
            }
        }
    }

    pub async fn delete_telegram_bridge(&self, bridge_id: Uuid) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => Ok(store.delete_telegram_bridge(bridge_id)),

            Self::Postgres(store) => store.delete_telegram_bridge(bridge_id).await,
        }
    }

    // Agent 11 (#100, #395): Workflow Builder

    pub fn set_workflows_quota_for_test(&self, quota: Option<(usize, usize)>) {
        if let Self::Memory(store) = self {
            store.set_workflows_quota_for_test(quota);
        }
    }

    pub fn insert_workflow_definition_raw_for_test(&self, wf: WorkflowDefinition) {
        if let Self::Memory(store) = self {
            store.insert_workflow_definition_raw_for_test(wf);
        }
    }

    pub async fn create_workflow_definition(
        &self,
        wf: WorkflowDefinition,
        actor_id: Option<&str>,
    ) -> anyhow::Result<WorkflowDefinition> {
        match self {
            Self::Memory(store) => store.create_workflow_definition(wf, actor_id),
            Self::Postgres(store) => store.create_workflow_definition(wf, actor_id).await,
        }
    }

    pub async fn get_workflow_definition(
        &self,
        id: Uuid,
    ) -> anyhow::Result<Option<WorkflowDefinition>> {
        match self {
            Self::Memory(store) => Ok(store.get_workflow_definition(id)),
            Self::Postgres(store) => store.get_workflow_definition(id).await,
        }
    }

    pub async fn list_workflow_definitions(
        &self,
        guild_id: &str,
    ) -> anyhow::Result<Vec<WorkflowDefinition>> {
        match self {
            Self::Memory(store) => Ok(store.list_workflow_definitions(guild_id)),
            Self::Postgres(store) => store.list_workflow_definitions(guild_id).await,
        }
    }

    pub async fn list_workflow_definitions_page(
        &self,
        guild_id: &str,
        limit: usize,
        cursor: Option<&str>,
    ) -> anyhow::Result<WorkflowDefinitionsPage> {
        match self {
            Self::Memory(store) => store.list_workflow_definitions_page(guild_id, limit, cursor),
            Self::Postgres(store) => {
                store
                    .list_workflow_definitions_page(guild_id, limit, cursor)
                    .await
            }
        }
    }

    pub async fn delete_workflow_definition(
        &self,
        guild_id: &str,
        id: Uuid,
        actor_id: Option<&str>,
    ) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => store.delete_workflow_definition(guild_id, id, actor_id),
            Self::Postgres(store) => {
                store
                    .delete_workflow_definition(guild_id, id, actor_id)
                    .await
            }
        }
    }

    pub async fn record_workflow_run(
        &self,

        run: WorkflowRunExecution,
    ) -> anyhow::Result<WorkflowRunExecution> {
        match self {
            Self::Memory(store) => Ok(store.record_workflow_run(run)),

            Self::Postgres(store) => store.record_workflow_run(run).await,
        }
    }

    // Agent 12 (#101): GitLab

    pub async fn upsert_gitlab_subscription(
        &self,

        sub: GitLabSubscription,
    ) -> anyhow::Result<GitLabSubscription> {
        match self {
            Self::Memory(store) => Ok(store.upsert_gitlab_subscription(sub)),

            Self::Postgres(store) => store.upsert_gitlab_subscription(sub).await,
        }
    }

    pub async fn get_gitlab_subscription(
        &self,

        guild_id: &str,

        host: &str,

        project_id: &str,
    ) -> anyhow::Result<Option<GitLabSubscription>> {
        match self {
            Self::Memory(store) => Ok(store.get_gitlab_subscription(guild_id, host, project_id)),

            Self::Postgres(store) => {
                store
                    .get_gitlab_subscription(guild_id, host, project_id)
                    .await
            }
        }
    }

    // Agent 13 (#102): VK Integration

    pub async fn upsert_vk_subscription(
        &self,

        sub: VkSubscription,
    ) -> anyhow::Result<VkSubscription> {
        match self {
            Self::Memory(store) => Ok(store.upsert_vk_subscription(sub)),

            Self::Postgres(store) => store.upsert_vk_subscription(sub).await,
        }
    }

    pub async fn get_vk_subscription(
        &self,

        guild_id: &str,

        group_id: &str,
    ) -> anyhow::Result<Option<VkSubscription>> {
        match self {
            Self::Memory(store) => Ok(store.get_vk_subscription(guild_id, group_id)),

            Self::Postgres(store) => store.get_vk_subscription(guild_id, group_id).await,
        }
    }

    // Agent 14 (#103): Reddit

    pub async fn upsert_reddit_subscription(
        &self,

        sub: RedditSubscription,
    ) -> anyhow::Result<RedditSubscription> {
        match self {
            Self::Memory(store) => Ok(store.upsert_reddit_subscription(sub)),

            Self::Postgres(store) => store.upsert_reddit_subscription(sub).await,
        }
    }

    pub async fn get_reddit_subscription(
        &self,

        guild_id: &str,

        subreddit: &str,
    ) -> anyhow::Result<Option<RedditSubscription>> {
        match self {
            Self::Memory(store) => Ok(store.get_reddit_subscription(guild_id, subreddit)),

            Self::Postgres(store) => store.get_reddit_subscription(guild_id, subreddit).await,
        }
    }

    // Agent 15 (#104): Gaming Hub

    pub async fn update_gaming_hub_game_status(
        &self,

        status: GamingHubGameStatus,
    ) -> anyhow::Result<GamingHubGameStatus> {
        match self {
            Self::Memory(store) => Ok(store.update_gaming_hub_game_status(status)),

            Self::Postgres(store) => store.update_gaming_hub_game_status(status).await,
        }
    }

    pub async fn list_gaming_hub_game_statuses(
        &self,

        game_id: Option<&str>,
    ) -> anyhow::Result<Vec<GamingHubGameStatus>> {
        match self {
            Self::Memory(store) => Ok(store.list_gaming_hub_game_statuses(game_id)),

            Self::Postgres(store) => store.list_gaming_hub_game_statuses(game_id).await,
        }
    }

    // Agent 16 (#105): Social Publisher

    pub async fn create_social_draft(
        &self,
        draft: SocialPublicationDraft,
    ) -> anyhow::Result<SocialPublicationDraft> {
        match self {
            Self::Memory(store) => store.create_social_draft(draft),
            Self::Postgres(store) => store.create_social_draft(draft).await,
        }
    }

    pub async fn list_social_drafts(
        &self,
        guild_id: &str,
    ) -> anyhow::Result<Vec<SocialPublicationDraft>> {
        match self {
            Self::Memory(store) => Ok(store.list_social_drafts(guild_id)),
            Self::Postgres(store) => store.list_social_drafts(guild_id).await,
        }
    }

    pub async fn list_social_drafts_page(
        &self,
        guild_id: &str,
        status: Option<&str>,
        limit: usize,
        cursor: Option<(&Timestamp, &Uuid)>,
    ) -> anyhow::Result<SocialDraftsPage> {
        match self {
            Self::Memory(store) => {
                Ok(store.list_social_drafts_page(guild_id, status, limit, cursor))
            }
            Self::Postgres(store) => {
                store
                    .list_social_drafts_page(guild_id, status, limit, cursor)
                    .await
            }
        }
    }

    pub fn set_social_drafts_quota_for_test(&self, quota: Option<usize>) {
        if let Self::Memory(store) = self {
            store.set_social_drafts_quota_for_test(quota);
        }
    }

    pub async fn approve_social_draft(
        &self,
        guild_id: &str,
        id: Uuid,
        approver_id: &str,
    ) -> anyhow::Result<Result<SocialPublicationDraft, SocialDraftApprovalError>> {
        match self {
            Self::Memory(store) => store.approve_social_draft(guild_id, id, approver_id),
            Self::Postgres(store) => store.approve_social_draft(guild_id, id, approver_id).await,
        }
    }

    pub async fn reject_social_draft(
        &self,
        guild_id: &str,
        id: Uuid,
        actor_id: &str,
        reason: Option<&str>,
    ) -> anyhow::Result<Result<SocialPublicationDraft, SocialDraftApprovalError>> {
        match self {
            Self::Memory(store) => store.reject_social_draft(guild_id, id, actor_id, reason),
            Self::Postgres(store) => {
                store
                    .reject_social_draft(guild_id, id, actor_id, reason)
                    .await
            }
        }
    }

    // Agent 17 & 18 (#106): AI + MCP

    pub async fn get_or_create_ai_budget(&self, guild_id: &str) -> anyhow::Result<AiGuildBudget> {
        match self {
            Self::Memory(store) => Ok(store.get_or_create_ai_budget(guild_id)),

            Self::Postgres(store) => store.get_or_create_ai_budget(guild_id).await,
        }
    }

    pub async fn record_ai_usage(
        &self,

        guild_id: &str,

        tokens: i64,

        usd: f64,
    ) -> anyhow::Result<AiGuildBudget> {
        match self {
            Self::Memory(store) => store.record_ai_usage(guild_id, tokens, usd),

            Self::Postgres(store) => store.record_ai_usage(guild_id, tokens, usd).await,
        }
    }

    pub async fn record_metering_event_once(
        &self,
        guild_id: &str,
        provider: &str,
        request_id: &str,
        tokens: i64,
        usd: f64,
    ) -> anyhow::Result<AiGuildBudget> {
        match self {
            Self::Memory(store) => {
                store.record_metering_event_once(guild_id, provider, request_id, tokens, usd)
            }
            Self::Postgres(store) => {
                store
                    .record_metering_event_once(guild_id, provider, request_id, tokens, usd)
                    .await
            }
        }
    }

    pub async fn prune_ai_metering_events(
        &self,
        cutoff: Timestamp,
        limit: usize,
    ) -> anyhow::Result<u64> {
        match self {
            Self::Memory(store) => Ok(store.prune_ai_metering_events(cutoff, limit)),
            Self::Postgres(store) => store.prune_ai_metering_events(cutoff, limit).await,
        }
    }

    pub async fn create_ai_document(
        &self,

        doc: AiKnowledgeDocument,
    ) -> anyhow::Result<AiKnowledgeDocument> {
        match self {
            Self::Memory(store) => store.create_ai_document(doc),

            Self::Postgres(store) => store.create_ai_document(doc).await,
        }
    }

    pub async fn delete_ai_document(&self, guild_id: &str, doc_id: Uuid) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => Ok(store.delete_ai_document(guild_id, doc_id)),
            Self::Postgres(store) => store.delete_ai_document(guild_id, doc_id).await,
        }
    }

    pub async fn search_ai_documents(
        &self,
        guild_id: &str,
        user_channels: &[String],
        query: &str,
        limit: usize,
    ) -> anyhow::Result<Vec<AiKnowledgeDocument>> {
        match self {
            Self::Memory(store) => {
                Ok(store.search_ai_documents(guild_id, user_channels, query, limit))
            }
            Self::Postgres(store) => {
                store
                    .search_ai_documents(guild_id, user_channels, query, limit)
                    .await
            }
        }
    }

    pub async fn upsert_mcp_tool_authorization(
        &self,

        auth: McpToolAuthorization,
    ) -> anyhow::Result<McpToolAuthorization> {
        match self {
            Self::Memory(store) => Ok(store.upsert_mcp_tool_authorization(auth)),

            Self::Postgres(store) => store.upsert_mcp_tool_authorization(auth).await,
        }
    }

    pub async fn get_mcp_tool_authorizations(
        &self,

        guild_id: &str,
    ) -> anyhow::Result<Vec<McpToolAuthorization>> {
        match self {
            Self::Memory(store) => Ok(store.get_mcp_tool_authorizations(guild_id)),

            Self::Postgres(store) => store.get_mcp_tool_authorizations(guild_id).await,
        }
    }

    // Agent 19 (#107, #404): Plugin Marketplace

    pub fn set_marketplace_quota_for_test(&self, quota: Option<usize>) {
        if let Self::Memory(store) = self {
            store.set_marketplace_quota_for_test(quota);
        }
    }

    pub async fn get_marketplace_package(
        &self,
        plugin_id: &str,
    ) -> anyhow::Result<Option<PluginMarketplacePackage>> {
        match self {
            Self::Memory(store) => Ok(store.get_marketplace_package(plugin_id)),
            Self::Postgres(store) => store.get_marketplace_package(plugin_id).await,
        }
    }

    pub async fn publish_marketplace_package(
        &self,
        pkg: PluginMarketplacePackage,
    ) -> anyhow::Result<PluginMarketplacePackage> {
        match self {
            Self::Memory(store) => store.publish_marketplace_package(pkg),
            Self::Postgres(store) => store.publish_marketplace_package(pkg).await,
        }
    }

    pub async fn list_marketplace_packages(&self) -> anyhow::Result<Vec<PluginMarketplacePackage>> {
        match self {
            Self::Memory(store) => Ok(store.list_marketplace_packages()),
            Self::Postgres(store) => store.list_marketplace_packages().await,
        }
    }

    pub async fn list_marketplace_packages_page(
        &self,
        limit: usize,
        cursor: Option<&str>,
    ) -> anyhow::Result<MarketplacePackagesPage> {
        match self {
            Self::Memory(store) => store.list_marketplace_packages_page(limit, cursor),
            Self::Postgres(store) => store.list_marketplace_packages_page(limit, cursor).await,
        }
    }

    pub async fn get_marketplace_release(
        &self,
        plugin_id: &str,
        version: &str,
    ) -> anyhow::Result<Option<PluginMarketplaceRelease>> {
        match self {
            Self::Memory(store) => Ok(store.get_marketplace_release(plugin_id, version)),
            Self::Postgres(store) => store.get_marketplace_release(plugin_id, version).await,
        }
    }

    pub async fn list_marketplace_releases_page(
        &self,
        plugin_id: &str,
        limit: usize,
        cursor: Option<&str>,
    ) -> anyhow::Result<Option<MarketplaceReleasesPage>> {
        match self {
            Self::Memory(store) => store.list_marketplace_releases_page(plugin_id, limit, cursor),
            Self::Postgres(store) => {
                store
                    .list_marketplace_releases_page(plugin_id, limit, cursor)
                    .await
            }
        }
    }

    pub async fn install_plugin_package(
        &self,

        install: PluginGuildInstallation,
    ) -> anyhow::Result<PluginGuildInstallation> {
        match self {
            Self::Memory(store) => store.install_plugin_package(install),

            Self::Postgres(store) => store.install_plugin_package(install).await,
        }
    }

    pub async fn list_installed_plugins(
        &self,

        guild_id: &str,
    ) -> anyhow::Result<Vec<PluginGuildInstallation>> {
        match self {
            Self::Memory(store) => Ok(store.list_installed_plugins(guild_id)),

            Self::Postgres(store) => store.list_installed_plugins(guild_id).await,
        }
    }

    pub async fn list_unresolved_plugin_installations(
        &self,
        guild_id: &str,
    ) -> anyhow::Result<Vec<UnresolvedPluginInstallation>> {
        match self {
            Self::Memory(_) => Ok(Vec::new()),
            Self::Postgres(store) => store.list_unresolved_plugin_installations(guild_id).await,
        }
    }

    pub async fn uninstall_plugin_package(
        &self,

        guild_id: &str,

        plugin_id: &str,
    ) -> anyhow::Result<bool> {
        match self {
            Self::Memory(store) => Ok(store.uninstall_plugin_package(guild_id, plugin_id)),

            Self::Postgres(store) => store.uninstall_plugin_package(guild_id, plugin_id).await,
        }
    }

    pub async fn record_asset_usage_batch(
        &self,
        daily_items: &[crate::asset_analytics::AssetUsageDaily],
        inventory_items: &[crate::asset_analytics::AssetInventoryItem],
    ) -> anyhow::Result<usize> {
        match self {
            Self::Memory(store) => store.record_asset_usage_batch(daily_items, inventory_items),
            Self::Postgres(store) => {
                store
                    .record_asset_usage_batch(daily_items, inventory_items)
                    .await
            }
        }
    }

    pub async fn get_asset_usage_summary(
        &self,
        guild_id: &str,
        kind: Option<crate::asset_analytics::AssetKind>,
        period: &str,
    ) -> anyhow::Result<crate::asset_analytics::AssetUsageSummary> {
        match self {
            Self::Memory(store) => store.get_asset_usage_summary(guild_id, kind, period),
            Self::Postgres(store) => store.get_asset_usage_summary(guild_id, kind, period).await,
        }
    }

    pub async fn list_asset_inventory(
        &self,
        guild_id: &str,
        kind: Option<crate::asset_analytics::AssetKind>,
    ) -> anyhow::Result<Vec<crate::asset_analytics::AssetUsageStat>> {
        match self {
            Self::Memory(store) => store.list_asset_inventory(guild_id, kind),
            Self::Postgres(store) => store.list_asset_inventory(guild_id, kind).await,
        }
    }

    pub async fn sync_guild_inventory_active_state(
        &self,
        guild_id: &str,
        kind: crate::asset_analytics::AssetKind,
        active_ids: &[String],
    ) -> anyhow::Result<usize> {
        match self {
            Self::Memory(store) => {
                store.sync_guild_inventory_active_state(guild_id, kind, active_ids)
            }
            Self::Postgres(store) => {
                store
                    .sync_guild_inventory_active_state(guild_id, kind, active_ids)
                    .await
            }
        }
    }

    pub async fn reconcile_guild_inventory(
        &self,
        guild_id: &str,
        kind: crate::asset_analytics::AssetKind,
        active_items: &[crate::asset_analytics::AssetInventoryItem],
    ) -> anyhow::Result<usize> {
        match self {
            Self::Memory(store) => store.reconcile_guild_inventory(guild_id, kind, active_items),
            Self::Postgres(store) => {
                store
                    .reconcile_guild_inventory(guild_id, kind, active_items)
                    .await
            }
        }
    }

    pub async fn prune_asset_analytics(
        &self,
        guild_id: Option<&str>,
        older_than_days: u32,
    ) -> anyhow::Result<usize> {
        match self {
            Self::Memory(store) => store.prune_asset_analytics(guild_id, older_than_days),
            Self::Postgres(store) => store.prune_asset_analytics(guild_id, older_than_days).await,
        }
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    #[tokio::test]

    async fn test_update_module_settings_with_audit_atomic_success_and_rollback() {
        let store = Storage::Memory(MemoryStore::default());

        let guild_id = "100000000000000001";

        let module_id = "moderation";

        // 1. Successful atomic update

        let initial_config = serde_json::json!({"action": "log"});

        let updated = store
            .update_module_settings_with_audit(UpdateModuleSettingsParams {
                guild_id,

                module_id,

                enabled: true,

                config: initial_config.clone(),

                actor_id: Some("admin_1"),

                audit_event: "module_settings_updated",

                audit_data: serde_json::json!({"module_id": module_id, "enabled": true}),
            })
            .await
            .expect("update should succeed");

        assert!(updated.enabled);

        assert_eq!(updated.config, initial_config);

        let fetched = store
            .get_module_settings(guild_id, module_id)
            .await
            .unwrap()
            .unwrap();

        assert!(fetched.enabled);

        // 2. Inject audit failure

        store.inject_audit_failure(true);

        let new_config = serde_json::json!({"action": "ban"});

        let failed_result = store
            .update_module_settings_with_audit(UpdateModuleSettingsParams {
                guild_id,

                module_id,

                enabled: false,

                config: new_config,

                actor_id: Some("admin_1"),

                audit_event: "module_settings_updated",

                audit_data: serde_json::json!({"module_id": module_id, "enabled": false}),
            })
            .await;

        assert!(failed_result.is_err());

        // 3. Verify rollback: settings must remain exactly as before

        let after_rollback = store
            .get_module_settings(guild_id, module_id)
            .await
            .unwrap()
            .unwrap();

        assert!(
            after_rollback.enabled,
            "module must still be enabled due to atomic rollback"
        );

        assert_eq!(
            after_rollback.config, initial_config,
            "config must remain unmutated"
        );

        // 4. Test unconfigured module fresh rollback

        let unconfigured_mod = "automod";

        let failed_fresh = store
            .update_module_settings_with_audit(UpdateModuleSettingsParams {
                guild_id,

                module_id: unconfigured_mod,

                enabled: true,

                config: serde_json::json!({}),

                actor_id: Some("admin_1"),

                audit_event: "module_settings_updated",

                audit_data: serde_json::json!({}),
            })
            .await;

        assert!(failed_fresh.is_err());

        let fetched_fresh = store
            .get_module_settings(guild_id, unconfigured_mod)
            .await
            .unwrap();

        assert!(
            fetched_fresh.is_none(),
            "unconfigured module settings must not exist after rollback"
        );
    }

    #[tokio::test]
    async fn test_store_item_negative_price_and_stock_rejected() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_id = "guild_123";

        // Negative price rejected
        let res_neg_price = store
            .create_store_item(guild_id, "Bad Item", "Desc", -10, None, None)
            .await;
        assert!(res_neg_price.is_err());
        assert!(
            res_neg_price
                .unwrap_err()
                .to_string()
                .contains("price must be non-negative")
        );

        // Negative stock rejected
        let res_neg_stock = store
            .create_store_item(guild_id, "Bad Item", "Desc", 10, None, Some(-1))
            .await;
        assert!(res_neg_stock.is_err());
        assert!(
            res_neg_stock
                .unwrap_err()
                .to_string()
                .contains("stock must be non-negative")
        );

        // Zero price (free) and positive price allowed
        let free_item = store
            .create_store_item(guild_id, "Free Item", "Desc", 0, None, Some(5))
            .await
            .expect("price 0 should be allowed");
        assert_eq!(free_item.price, 0);

        let paid_item = store
            .create_store_item(guild_id, "Paid Item", "Desc", 100, None, Some(5))
            .await
            .expect("positive price should be allowed");
        assert_eq!(paid_item.price, 100);
    }

    #[tokio::test]
    async fn test_purchase_store_item_rejects_negative_price_without_side_effects() {
        let mem = MemoryStore::default();
        let corrupt_id = Uuid::new_v4();
        let guild_id = "guild_123";
        let user_id = "user_456";

        // Manually insert corrupted store item with negative price
        mem.store_items.insert(
            corrupt_id,
            StoreItem {
                id: corrupt_id,
                guild_id: guild_id.to_owned(),
                name: "Corrupt Item".to_owned(),
                description: "Test".to_owned(),
                price: -100,
                role_id: None,
                stock: Some(5),
                created_at: Timestamp::now(),
            },
        );

        let store = Storage::Memory(mem);
        let purchase_res = store
            .purchase_store_item(guild_id, user_id, corrupt_id, None)
            .await;
        assert!(purchase_res.is_err());
        assert!(
            purchase_res
                .unwrap_err()
                .to_string()
                .contains("stored store item has invalid negative price")
        );

        // Verify balance was NOT modified (user still has 0, did NOT gain coins)
        let progress = store.get_member_progress(guild_id, user_id).await.unwrap();
        assert_eq!(progress.coins, 0, "buyer balance must not increase");

        // Verify stock was NOT decremented
        let items = store.list_store_items(guild_id).await.unwrap();
        let corrupt_item = items.iter().find(|i| i.id == corrupt_id).unwrap();
        assert_eq!(corrupt_item.stock, Some(5), "stock must not decrement");
    }

    #[tokio::test]
    async fn test_purchase_store_item_role_snapshot_and_fulfillment_tracking() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_id = "guild_role_test";
        let user_id = "user_buyer";

        store
            .adjust_member_progress(guild_id, user_id, 0, 500, 0)
            .await
            .unwrap();

        let item = store
            .create_store_item(
                guild_id,
                "VIP Role",
                "Grants VIP status",
                200,
                Some("123456789012345678"),
                Some(10),
            )
            .await
            .unwrap();

        let (purchased_item, purchase, remaining) = store
            .purchase_store_item(guild_id, user_id, item.id, None)
            .await
            .unwrap();

        assert_eq!(purchased_item.id, item.id);
        assert_eq!(remaining, 300);
        assert_eq!(purchase.item_id, item.id);
        assert_eq!(purchase.price_paid, 200);
        assert_eq!(purchase.role_id, Some("123456789012345678".to_string()));
        assert_eq!(purchase.fulfillment_status, "pending");
        assert!(purchase.fulfilled_at.is_none());

        let now = Timestamp::now();
        store
            .update_store_purchase_fulfillment(purchase.id, "completed", None, Some(now))
            .await
            .unwrap();

        let updated_purchase = store
            .get_store_purchase(purchase.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(updated_purchase.fulfillment_status, "completed");
        assert_eq!(updated_purchase.fulfilled_at, Some(now));

        let list = store
            .list_store_purchases(guild_id, Some(user_id))
            .await
            .unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, purchase.id);
        assert_eq!(list[0].role_id, Some("123456789012345678".to_string()));
    }

    #[test]
    fn test_validate_snowflake_comprehensive_rules() {
        // Valid snowflakes
        assert_eq!(
            validate_snowflake("role_id", "100000000000000001").unwrap(),
            100000000000000001
        );
        assert_eq!(validate_snowflake("role_id", "42").unwrap(), 42);

        // Empty and whitespace
        assert!(validate_snowflake("role_id", "").is_err());
        assert!(validate_snowflake("role_id", "   ").is_err());
        assert!(validate_snowflake("role_id", " 42 ").is_err());
        assert!(validate_snowflake("role_id", "42 ").is_err());
        assert!(validate_snowflake("role_id", " 42").is_err());
        assert!(validate_snowflake("role_id", "\t42").is_err());
        assert!(validate_snowflake("role_id", "42\n").is_err());

        // Zero
        assert!(validate_snowflake("role_id", "0").is_err());
        assert!(validate_snowflake("role_id", "0000").is_err());

        // Non-digits, traversal, and invalid characters
        assert!(validate_snowflake("role_id", "role_color_vip").is_err());
        assert!(
            validate_snowflake("role_id", "../../../../../guilds/333/members/444/roles/555")
                .is_err()
        );
        assert!(validate_snowflake("role_id", "123/456").is_err());
        assert!(validate_snowflake("role_id", "123?456").is_err());
        assert!(validate_snowflake("role_id", "123#456").is_err());
        assert!(validate_snowflake("role_id", "-100").is_err());
        assert!(validate_snowflake("role_id", "12.34").is_err());

        // u64 overflow (2^64)
        assert!(validate_snowflake("role_id", "18446744073709551616").is_err());
    }

    #[tokio::test]
    async fn test_create_store_item_rejects_traversal_role_id() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_id = "guild_123";

        let bad_role = store
            .create_store_item(
                guild_id,
                "Malicious Item",
                "desc",
                100,
                Some("../../../../../guilds/333/members/444/roles/555"),
                Some(5),
            )
            .await;
        assert!(bad_role.is_err());
        assert!(
            bad_role
                .unwrap_err()
                .to_string()
                .contains("must contain only decimal digits")
        );

        let whitespace_role = store
            .create_store_item(
                guild_id,
                "Whitespace Item",
                "desc",
                100,
                Some(" 42 "),
                Some(5),
            )
            .await;
        assert!(whitespace_role.is_err());
        assert!(
            whitespace_role
                .unwrap_err()
                .to_string()
                .contains("must contain only decimal digits")
        );
    }

    #[tokio::test]
    async fn test_purchase_store_item_rejects_corrupted_traversal_role_without_debit() {
        let mem = MemoryStore::default();
        let bad_item_id = Uuid::new_v4();
        let guild_id = "guild_456";
        let user_id = "user_789";

        // Give user 1000 coins
        mem.adjust_member_progress(guild_id, user_id, 0, 1000, 0);

        // Directly insert a corrupted store item that somehow bypassed validation (e.g. legacy DB row)
        mem.store_items.insert(
            bad_item_id,
            StoreItem {
                id: bad_item_id,
                guild_id: guild_id.to_owned(),
                name: "Corrupted Item".to_owned(),
                description: "Test".to_owned(),
                price: 250,
                role_id: Some("../../../../../guilds/333/members/444/roles/555".to_owned()),
                stock: Some(5),
                created_at: Timestamp::now(),
            },
        );

        let store = Storage::Memory(mem);
        let res = store
            .purchase_store_item(guild_id, user_id, bad_item_id, None)
            .await;
        assert!(res.is_err());
        assert!(
            res.unwrap_err()
                .to_string()
                .contains("must contain only decimal digits")
        );

        // Verify balance was NOT modified (user still has 1000)
        let progress = store.get_member_progress(guild_id, user_id).await.unwrap();
        assert_eq!(
            progress.coins, 1000,
            "coins must NOT be deducted for invalid role item"
        );

        // Verify stock was NOT decremented
        let items = store.list_store_items(guild_id).await.unwrap();
        let item = items.iter().find(|i| i.id == bad_item_id).unwrap();
        assert_eq!(item.stock, Some(5), "stock must NOT be decremented");
    }

    #[test]
    fn test_url_standard_normalization_behavior() {
        let base = "https://discord.com/api/v10";
        let role_traversal = "../../../../../guilds/333/members/444/roles/555";
        let full = format!("{base}/guilds/111/members/222/roles/{role_traversal}");
        let parsed = reqwest::Url::parse(&full).unwrap();
        // Demonstrates that WHATWG URL Standard normalizes ../ away into /api/v10/guilds/333/members/444/roles/555
        assert_eq!(parsed.path(), "/api/v10/guilds/333/members/444/roles/555");
        // And confirms our guard detects the manipulation:
        let expected_suffix = "/guilds/111/members/222/roles/".to_owned() + role_traversal;
        assert!(!parsed.path().ends_with(&expected_suffix));
    }

    #[tokio::test]
    async fn test_member_identity_history_dedup_retention_and_isolation() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_1 = "100000000000000001";
        let guild_2 = "100000000000000002";
        let user_id = "200000000000000001";

        let change1 = store
            .record_member_identity_change(
                guild_1,
                user_id,
                "nickname",
                Some("Alpha"),
                Some("Beta"),
                90,
            )
            .await
            .unwrap();
        assert!(change1.is_some());

        let dup = store
            .record_member_identity_change(
                guild_1,
                user_id,
                "nickname",
                Some("Beta"),
                Some(" Beta "),
                90,
            )
            .await
            .unwrap();
        assert!(
            dup.is_none(),
            "Identical change must not produce a history record"
        );

        let change2 = store
            .record_member_identity_change(
                guild_1,
                user_id,
                "nickname",
                Some("Beta"),
                Some("Charlie"),
                90,
            )
            .await
            .unwrap();
        assert!(change2.is_some());

        let history = store
            .get_member_identity_history(guild_1, user_id, 10)
            .await
            .unwrap();
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].new_value, Some("Charlie".to_string()));
        assert_eq!(history[1].new_value, Some("Beta".to_string()));

        let g2_history = store
            .get_member_identity_history(guild_2, user_id, 10)
            .await
            .unwrap();
        assert_eq!(
            g2_history.len(),
            0,
            "Identity history must be strictly per-guild isolated"
        );
    }

    #[tokio::test]
    async fn test_member_identity_history_janitor_and_lifecycle() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_id = "100000000000000001";
        let user_id = "200000000000000001";
        let now = Timestamp::now();

        // 1. Insert a non-expired record and an expired record
        let active_rec = MemberIdentityRecord {
            id: Uuid::new_v4(),
            guild_id: guild_id.to_string(),
            user_id: user_id.to_string(),
            kind: "nickname".to_string(),
            old_value: Some("OldNick".to_string()),
            new_value: Some("ActiveNick".to_string()),
            observed_at: now - days(1),
            expires_at: now + days(30),
        };
        let expired_rec = MemberIdentityRecord {
            id: Uuid::new_v4(),
            guild_id: guild_id.to_string(),
            user_id: user_id.to_string(),
            kind: "nickname".to_string(),
            old_value: Some("ActiveNick".to_string()),
            new_value: Some("ExpiredNick".to_string()),
            observed_at: now - days(95),
            expires_at: now - days(5),
        };

        store.insert_raw_identity_record(active_rec);
        store.insert_raw_identity_record(expired_rec);

        // Both are physically present in the store
        assert_eq!(store.raw_identity_history_count(), Some(2));

        // Logical read filters out expired record
        let logical_history = store
            .get_member_identity_history(guild_id, user_id, 10)
            .await
            .unwrap();
        assert_eq!(logical_history.len(), 1);
        assert_eq!(logical_history[0].new_value, Some("ActiveNick".to_string()));

        // Run cleanup - should prune exactly 1 record
        let pruned = store.cleanup_expired_identity_history().await.unwrap();
        assert_eq!(pruned, 1);
        assert_eq!(store.raw_identity_history_count(), Some(1));

        // Second run is idempotent
        let pruned_again = store.cleanup_expired_identity_history().await.unwrap();
        assert_eq!(pruned_again, 0);
        assert_eq!(store.raw_identity_history_count(), Some(1));

        // 2. Test janitor loop execution and graceful shutdown
        let janitor_store = store.clone();
        let (shutdown_tx, shutdown_rx) = tokio::sync::broadcast::channel(1);

        // Insert another expired record
        let expired_rec_2 = MemberIdentityRecord {
            id: Uuid::new_v4(),
            guild_id: guild_id.to_string(),
            user_id: user_id.to_string(),
            kind: "global_name".to_string(),
            old_value: None,
            new_value: Some("OldGlobal".to_string()),
            observed_at: now - days(100),
            expires_at: now - days(10),
        };
        store.insert_raw_identity_record(expired_rec_2);
        assert_eq!(store.raw_identity_history_count(), Some(2));

        let janitor_task = tokio::spawn(run_identity_history_janitor(
            janitor_store,
            shutdown_rx,
            std::time::Duration::from_millis(20),
        ));

        // Wait for janitor to tick
        tokio::time::sleep(std::time::Duration::from_millis(60)).await;
        assert_eq!(store.raw_identity_history_count(), Some(1));

        // Trigger shutdown and wait for janitor to stop cleanly
        let _ = shutdown_tx.send(());
        let res = tokio::time::timeout(std::time::Duration::from_millis(500), janitor_task).await;
        assert!(
            res.is_ok(),
            "janitor must terminate cleanly upon shutdown signal"
        );
    }

    #[tokio::test]
    async fn test_member_search_multicriteria_and_pagination() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_1 = "100000000000000001";
        let guild_2 = "100000000000000002";
        let user_a = "200000000000000001";
        let user_b = "200000000000000002";
        let user_c = "200000000000000003";

        let now = Timestamp::now();
        let one_hour_ago = now - SignedDuration::from_hours(1);
        let two_days_ago = now - days(2);

        let role_a = ["9991".to_string()];
        let role_b = ["9992".to_string()];

        store
            .upsert_member_snapshot(UpsertMemberSnapshotParams {
                guild_id: guild_1,
                user_id: user_a,
                username: "alice",
                global_name: Some("AliceInWonderland"),
                nickname: Some("Ali"),
                role_ids: &role_a,
                joined_at: Some(one_hour_ago),
            })
            .await
            .unwrap();

        store
            .upsert_member_snapshot(UpsertMemberSnapshotParams {
                guild_id: guild_1,
                user_id: user_b,
                username: "bob",
                global_name: Some("BobTheBuilder"),
                nickname: None,
                role_ids: &role_b,
                joined_at: Some(two_days_ago),
            })
            .await
            .unwrap();

        store
            .upsert_member_snapshot(UpsertMemberSnapshotParams {
                guild_id: guild_2,
                user_id: user_c,
                username: "charlie",
                global_name: None,
                nickname: None,
                role_ids: &role_a,
                joined_at: Some(one_hour_ago),
            })
            .await
            .unwrap();

        if let Storage::Memory(ref mem) = store {
            mem.set_member_case_count(guild_1, user_a, 2);
        }

        let res_all = store
            .search_members(guild_1, &MemberSearchFilter::default())
            .await
            .unwrap();
        assert_eq!(res_all.len(), 2);
        assert_eq!(res_all[0].user_id, user_a);
        assert_eq!(res_all[1].user_id, user_b);

        let res_role = store
            .search_members(
                guild_1,
                &MemberSearchFilter {
                    role_ids: vec!["9991".to_string()],
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(res_role.len(), 1);
        assert_eq!(res_role[0].user_id, user_a);

        let res_exclude = store
            .search_members(
                guild_1,
                &MemberSearchFilter {
                    exclude_role_ids: vec!["9991".to_string()],
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(res_exclude.len(), 1);
        assert_eq!(res_exclude[0].user_id, user_b);

        let res_cases = store
            .search_members(
                guild_1,
                &MemberSearchFilter {
                    min_case_count: Some(2),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(res_cases.len(), 1);
        assert_eq!(res_cases[0].user_id, user_a);

        let res_joined = store
            .search_members(
                guild_1,
                &MemberSearchFilter {
                    joined_after: Some(now - days(1)),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(res_joined.len(), 1);
        assert_eq!(res_joined[0].user_id, user_a);

        assert!(res_all.iter().all(|r| r.user_id != user_c));
    }

    #[tokio::test]
    async fn test_member_search_keyset_pagination_and_performance() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_id = "111000000000000001";
        let now = Timestamp::now();

        // 1. Insert 5 users with varied joined_at (including duplicate timestamps, null, and large snowflakes > 2^53)
        // Snowflake > 2^53: 18_446_744_073_709_551_615 is max u64, e.g. "900719925474099991" > 2^53 (9007199254740992)
        let t1 = now - SignedDuration::from_hours(1);
        let t2 = now - SignedDuration::from_hours(2);

        let users = vec![
            ("100", "user_100", Some(t1)),
            ("200", "user_200", Some(t1)),
            ("900719925474099991", "user_large", Some(t2)),
            ("150", "user_null_1", None),
            ("250", "user_null_2", None),
        ];

        for (uid, uname, joined) in &users {
            store
                .upsert_member_snapshot(UpsertMemberSnapshotParams {
                    guild_id,
                    user_id: uid,
                    username: uname,
                    global_name: None,
                    nickname: None,
                    role_ids: &[],
                    joined_at: *joined,
                })
                .await
                .unwrap();
        }

        // Expected total order:
        // 1. "100" (t1)
        // 2. "200" (t1)
        // 3. "900719925474099991" (t2)
        // 4. "150" (None)
        // 5. "250" (None)

        // Page 1: limit 2
        let page1 = store
            .search_members(
                guild_id,
                &MemberSearchFilter {
                    limit: Some(2),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(page1.len(), 2);
        assert_eq!(page1[0].user_id, "100");
        assert_eq!(page1[1].user_id, "200");

        let cur1 = encode_member_search_cursor(page1[1].joined_at, &page1[1].user_id);

        // Page 2: limit 2 with cursor from page 1
        let page2 = store
            .search_members(
                guild_id,
                &MemberSearchFilter {
                    limit: Some(2),
                    cursor: Some(cur1),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(page2.len(), 2);
        assert_eq!(page2[0].user_id, "900719925474099991");
        assert_eq!(page2[1].user_id, "150");

        // Test cursor deletion resilience:
        // Delete user "900719925474099991" from the database
        let cur2 = encode_member_search_cursor(page2[0].joined_at, &page2[0].user_id);
        let removed = store
            .remove_member_snapshot(guild_id, "900719925474099991")
            .await
            .unwrap();
        assert!(removed);

        // Page with deleted cursor still seeks correctly without restarting from page 1
        let page_after_del = store
            .search_members(
                guild_id,
                &MemberSearchFilter {
                    limit: Some(2),
                    cursor: Some(cur2),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(page_after_del.len(), 2);
        assert_eq!(page_after_del[0].user_id, "150");
        assert_eq!(page_after_del[1].user_id, "250");

        // Page with cursor from NULL joined_at ("150")
        let cur_null =
            encode_member_search_cursor(page_after_del[0].joined_at, &page_after_del[0].user_id);
        assert!(cur_null.starts_with("null_"));
        let page_last = store
            .search_members(
                guild_id,
                &MemberSearchFilter {
                    limit: Some(2),
                    cursor: Some(cur_null),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(page_last.len(), 1);
        assert_eq!(page_last[0].user_id, "250");
    }

    #[tokio::test]
    async fn test_card_trade_validation_and_guild_isolation() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_1 = "guild_1";
        let guild_2 = "guild_2";
        let user_a = "user_a";
        let user_b = "user_b";

        let card_a = store
            .grant_user_card(guild_1, user_a, "card_1", "Card 1", "Common")
            .await
            .unwrap();
        let card_b = store
            .grant_user_card(guild_1, user_b, "card_2", "Card 2", "Rare")
            .await
            .unwrap();

        // 1. Cannot trade card with itself
        let self_trade = store
            .propose_card_trade(guild_1, user_a, card_a.id, user_b, card_a.id)
            .await;
        assert!(self_trade.is_err());

        // 2. Cross-guild trade rejection
        let normal_trade = store
            .propose_card_trade(guild_1, user_a, card_a.id, user_b, card_b.id)
            .await
            .unwrap();
        let wrong_guild = store
            .accept_card_trade(guild_2, normal_trade.id, user_b)
            .await;
        assert!(wrong_guild.is_err());

        // 3. Normal trade succeeds
        let success = store
            .accept_card_trade(guild_1, normal_trade.id, user_b)
            .await
            .unwrap();
        assert!(success);

        // 4. Cannot re-accept already completed trade
        let reaccept = store
            .accept_card_trade(guild_1, normal_trade.id, user_b)
            .await;
        assert!(reaccept.is_err());
    }

    #[tokio::test]
    async fn test_ai_guild_budget_lifecycle_and_idempotent_reads() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_1 = "guild_ai_1";
        let guild_2 = "guild_ai_2";

        // 1. Initial read creates default budget
        let budget_1 = store
            .get_or_create_ai_budget(guild_1)
            .await
            .expect("initial get_or_create_ai_budget");
        assert_eq!(budget_1.guild_id, guild_1);
        assert_eq!(budget_1.monthly_token_limit, 1_000_000);
        assert_eq!(budget_1.used_tokens, 0);
        assert_eq!(budget_1.monthly_usd_limit, 10.0);
        assert_eq!(budget_1.used_usd, 0.0);
        assert!(!budget_1.is_halted);

        // 2. Repeated read returns identical values without mutation
        for _ in 0..10 {
            let repeated = store
                .get_or_create_ai_budget(guild_1)
                .await
                .expect("repeated get_or_create_ai_budget");
            assert_eq!(repeated.used_tokens, 0);
            assert_eq!(repeated.used_usd, 0.0);
            assert_eq!(repeated.reset_at, budget_1.reset_at);
        }

        // 3. Record AI usage
        let recorded = store
            .record_ai_usage(guild_1, 2500, 0.08)
            .await
            .expect("record_ai_usage");
        assert_eq!(recorded.used_tokens, 2500);
        assert_eq!(recorded.used_usd, 0.08);

        // 4. Repeated read after usage preserves recorded usage without resetting
        let after_usage = store
            .get_or_create_ai_budget(guild_1)
            .await
            .expect("get_or_create_ai_budget after usage");
        assert_eq!(after_usage.used_tokens, 2500);
        assert_eq!(after_usage.used_usd, 0.08);
        assert_eq!(after_usage.reset_at, budget_1.reset_at);

        // 5. Guild isolation
        let budget_2 = store
            .get_or_create_ai_budget(guild_2)
            .await
            .expect("guild 2 budget");
        assert_eq!(budget_2.guild_id, guild_2);
        assert_eq!(budget_2.used_tokens, 0);
        assert_eq!(budget_2.used_usd, 0.0);

        // 6. Negative values are rejected
        assert!(store.record_ai_usage(guild_1, -10, 0.0).await.is_err());
        assert!(store.record_ai_usage(guild_1, 10, -0.5).await.is_err());
    }

    #[tokio::test]
    async fn test_tupper_profile_prefix_uniqueness_and_concurrency() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_1 = "tupper_guild_1";
        let guild_2 = "tupper_guild_2";
        let user_a = "user_a";
        let user_b = "user_b";

        // 1. Initial creation succeeds
        let t1 = store
            .create_tupper_profile(guild_1, user_a, "Hero 1", None, "h:")
            .await
            .expect("initial tupper creation");
        assert_eq!(t1.name, "Hero 1");
        assert_eq!(t1.prefix_or_brackets, "h:");

        // 2. Duplicate prefix for same user and guild returns PrefixConflict
        let dup = store
            .create_tupper_profile(guild_1, user_a, "Hero 2", None, "h:")
            .await;
        assert!(matches!(dup, Err(TupperError::PrefixConflict)));

        // 3. Same prefix for distinct user in same guild succeeds
        let t_user_b = store
            .create_tupper_profile(guild_1, user_b, "Hero B", None, "h:")
            .await
            .expect("same prefix for distinct user must succeed");
        assert_eq!(t_user_b.user_id, user_b);

        // 4. Same prefix for same user in distinct guild succeeds
        let t_guild_2 = store
            .create_tupper_profile(guild_2, user_a, "Hero Guild 2", None, "h:")
            .await
            .expect("same prefix in distinct guild must succeed");
        assert_eq!(t_guild_2.guild_id, guild_2);

        // 5. Concurrent creation: 20 parallel tasks attempting to register the same prefix
        let concurrent_user = "user_concurrent";
        let mut handles = Vec::new();
        for i in 0..20 {
            let store_clone = store.clone();
            handles.push(tokio::spawn(async move {
                store_clone
                    .create_tupper_profile(
                        guild_1,
                        concurrent_user,
                        &format!("Concurrent Hero {i}"),
                        None,
                        "c:",
                    )
                    .await
            }));
        }

        let mut successes = 0;
        let mut conflicts = 0;
        for handle in handles {
            match handle.await.unwrap() {
                Ok(_) => successes += 1,
                Err(TupperError::PrefixConflict) => conflicts += 1,
                Err(e) => panic!("Unexpected error: {e:?}"),
            }
        }
        assert_eq!(successes, 1, "Exactly one concurrent attempt must succeed");
        assert_eq!(
            conflicts, 19,
            "Exactly 19 concurrent attempts must fail with PrefixConflict"
        );

        let list = store
            .list_tupper_profiles(guild_1, concurrent_user)
            .await
            .unwrap();
        assert_eq!(list.len(), 1);
    }

    #[tokio::test]
    async fn test_event_roster_monotonic_positions_and_fifo_promotion() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_id = "event_guild_1";

        let event = store
            .create_scheduled_event(
                guild_id,
                "Raid Night",
                "Description",
                Timestamp::now(),
                None,
                "UTC",
                Some(1), // capacity = 1
            )
            .await
            .expect("create scheduled event");

        // 1. A joins -> main, pos 1
        let a = store.join_event_roster(event.id, "user_a").await.unwrap();
        assert_eq!(a.role_type, "main");
        assert_eq!(a.position, 1);

        // 2. B joins -> reserve, pos 2
        let b = store.join_event_roster(event.id, "user_b").await.unwrap();
        assert_eq!(b.role_type, "reserve");
        assert_eq!(b.position, 2);

        // 3. C joins -> reserve, pos 3
        let c = store.join_event_roster(event.id, "user_c").await.unwrap();
        assert_eq!(c.role_type, "reserve");
        assert_eq!(c.position, 3);

        // 4. B leaves -> pos 2 deleted, remaining: A[1], C[3]
        let left_b = store.leave_event_roster(event.id, "user_b").await.unwrap();
        assert_eq!(left_b, None); // no promotion because B was reserve

        // 5. D joins -> MUST receive pos 4, NOT pos 3 (Issue #155)
        let d = store.join_event_roster(event.id, "user_d").await.unwrap();
        assert_eq!(d.role_type, "reserve");
        assert_eq!(d.position, 4, "New position must be MAX(position) + 1 = 4");

        // Verify active positions: 1, 3, 4 without duplicates
        let active = store.get_event_rosters(event.id).await.unwrap();
        let positions: Vec<i32> = active.iter().map(|r| r.position).collect();
        assert_eq!(positions, vec![1, 3, 4]);

        // 6. A leaves (main) -> C (reserve pos 3) MUST be promoted over D (reserve pos 4)
        let promoted = store.leave_event_roster(event.id, "user_a").await.unwrap();
        assert_eq!(
            promoted,
            Some("user_c".to_string()),
            "Oldest reserve C must be promoted"
        );

        let after_leave = store.get_event_rosters(event.id).await.unwrap();
        assert_eq!(after_leave.len(), 2);
        let c_active = after_leave.iter().find(|r| r.user_id == "user_c").unwrap();
        assert_eq!(c_active.role_type, "main");
        assert_eq!(c_active.position, 3);

        let d_active = after_leave.iter().find(|r| r.user_id == "user_d").unwrap();
        assert_eq!(d_active.role_type, "reserve");
        assert_eq!(d_active.position, 4);
    }

    #[tokio::test]
    async fn test_event_roster_stress_join_leave_no_duplicate_positions() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_id = "event_stress_guild";

        let event = store
            .create_scheduled_event(
                guild_id,
                "Stress Event",
                "Description",
                Timestamp::now(),
                None,
                "UTC",
                Some(5),
            )
            .await
            .unwrap();

        // Perform 100 alternating join and leave operations
        for i in 0..100 {
            let u_id = format!("user_{i}");
            store.join_event_roster(event.id, &u_id).await.unwrap();

            // Periodically drop a previous participant to create gaps in position sequences
            if i % 3 == 0 && i >= 3 {
                let drop_user = format!("user_{}", i - 2);
                let _ = store.leave_event_roster(event.id, &drop_user).await;
            }
        }

        let roster = store.get_event_rosters(event.id).await.unwrap();
        assert!(!roster.is_empty());

        // Verify that in all remaining participants, every position is unique!
        let mut seen_positions = std::collections::HashSet::new();
        for r in &roster {
            assert!(
                seen_positions.insert(r.position),
                "Duplicate position {} found in event roster",
                r.position
            );
        }
    }

    #[tokio::test]
    async fn test_cleanup_plan_lifecycle_isolation_and_atomic_consumption() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_1 = "100000000000000001";
        let guild_2 = "100000000000000002";
        let channel_id = "200000000000000001";
        let actor_1 = "300000000000000001";
        let actor_2 = "300000000000000002";
        let msgs = vec![
            "400000000000000001".to_string(),
            "400000000000000002".to_string(),
        ];

        // 1. Create plan with 60s TTL
        let plan = store
            .create_cleanup_plan(guild_1, channel_id, actor_1, &msgs, 60)
            .await
            .expect("create cleanup plan");
        assert_eq!(plan.guild_id, guild_1);
        assert_eq!(plan.channel_id, channel_id);
        assert_eq!(plan.actor_user_id, actor_1);
        assert_eq!(plan.message_ids_vec(), msgs);
        assert!(plan.consumed_at.is_none());

        // 2. Cross-guild get returns None
        let g2_get = store.get_cleanup_plan(guild_2, plan.id).await.unwrap();
        assert!(g2_get.is_none());

        // 3. Confirm by another actor in same guild fails
        let wrong_actor = store
            .consume_cleanup_plan(guild_1, plan.id, actor_2)
            .await
            .unwrap();
        assert!(
            wrong_actor.is_none(),
            "Actor mismatch must fail consumption"
        );

        // 4. Confirm in another guild fails
        let wrong_guild = store
            .consume_cleanup_plan(guild_2, plan.id, actor_1)
            .await
            .unwrap();
        assert!(
            wrong_guild.is_none(),
            "Guild mismatch must fail consumption"
        );

        // 5. Correct actor and guild succeeds
        let consumed = store
            .consume_cleanup_plan(guild_1, plan.id, actor_1)
            .await
            .unwrap()
            .expect("consumption should succeed");
        assert!(consumed.consumed_at.is_some());

        // 6. Second confirm fails (idempotent atomic consumption)
        let second_consume = store
            .consume_cleanup_plan(guild_1, plan.id, actor_1)
            .await
            .unwrap();
        assert!(
            second_consume.is_none(),
            "Already consumed plan must not be consumed again"
        );

        // 7. Expired plan test
        let expired_plan = store
            .create_cleanup_plan(guild_1, channel_id, actor_1, &msgs, -10)
            .await
            .unwrap();
        let consume_expired = store
            .consume_cleanup_plan(guild_1, expired_plan.id, actor_1)
            .await
            .unwrap();
        assert!(
            consume_expired.is_none(),
            "Expired plan must not be consumed"
        );
    }

    #[tokio::test]
    async fn test_companion_channel_mapping_and_lease_lifecycle() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_id = "111000000000000001";
        let voice_id = "222000000000000001";
        let text_id = "333000000000000001";
        let user_id = "444000000000000001";
        let generation = Uuid::new_v4();

        // 1. Initial listing is empty
        let initial_mappings = store.list_companion_mappings(guild_id).await.unwrap();
        assert!(initial_mappings.is_empty());

        // 2. Create mapping
        let created = store
            .upsert_companion_mapping(guild_id, voice_id, text_id, true, false)
            .await
            .unwrap();
        assert_eq!(created.guild_id, guild_id);
        assert_eq!(created.voice_channel_id, voice_id);
        assert_eq!(created.text_channel_id, text_id);
        assert!(created.allow_send_messages);
        assert!(!created.allow_read_history);

        // 3. Get mapping by voice
        let by_voice = store
            .get_companion_mapping_by_voice(guild_id, voice_id)
            .await
            .unwrap()
            .expect("mapping should exist");
        assert_eq!(by_voice.id, created.id);

        // 4. Overwrite mapping for same voice channel
        let updated_text = "333000000000000002";
        let updated = store
            .upsert_companion_mapping(guild_id, voice_id, updated_text, true, true)
            .await
            .unwrap();
        assert_eq!(updated.text_channel_id, updated_text);
        assert!(updated.allow_read_history);

        let list_after_update = store.list_companion_mappings(guild_id).await.unwrap();
        assert_eq!(list_after_update.len(), 1);
        assert_eq!(list_after_update[0].text_channel_id, updated_text);

        // 5. Leases lifecycle
        let no_lease = store
            .get_companion_lease(guild_id, updated_text, user_id)
            .await
            .unwrap();
        assert!(no_lease.is_none());

        let lease = store
            .record_companion_lease(RecordCompanionLeaseParams {
                guild_id,
                voice_channel_id: voice_id,
                text_channel_id: updated_text,
                user_id,
                generation,
                allow_bits: 1024,
                deny_bits: 0,
            })
            .await
            .unwrap();
        assert_eq!(lease.guild_id, guild_id);
        assert_eq!(lease.generation, generation);
        assert_eq!(lease.status, "active");
        assert_eq!(lease.allow_bits, 1024);

        // Test outbox lifecycle: mark revoke_pending
        let pending = store
            .mark_companion_lease_revoke_pending(guild_id, updated_text, user_id)
            .await
            .unwrap()
            .expect("lease should exist");
        assert_eq!(pending.status, "revoke_pending");

        // Failure records retry
        store
            .record_companion_lease_failure(
                guild_id,
                updated_text,
                user_id,
                "Discord 500 Internal Error",
            )
            .await
            .unwrap();

        let failed_lease = store
            .get_companion_lease(guild_id, updated_text, user_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(failed_lease.revoke_attempts, 1);
        assert!(failed_lease.last_error.unwrap().contains("Discord 500"));
        assert!(failed_lease.next_attempt_at.is_some());

        let fetched_lease = store
            .get_companion_lease(guild_id, updated_text, user_id)
            .await
            .unwrap()
            .expect("lease must exist");
        assert_eq!(fetched_lease.generation, generation);

        let active_leases = store.list_active_companion_leases(guild_id).await.unwrap();
        assert_eq!(active_leases.len(), 0);

        let pending_leases = store
            .list_pending_revoke_companion_leases(guild_id)
            .await
            .unwrap();
        assert_eq!(pending_leases.len(), 1);

        // 6. Delete lease
        let deleted_lease = store
            .delete_companion_lease(guild_id, updated_text, user_id)
            .await
            .unwrap()
            .expect("deleted lease returned");
        assert_eq!(deleted_lease.user_id, user_id);

        let active_after_del = store.list_active_companion_leases(guild_id).await.unwrap();
        assert!(active_after_del.is_empty());

        // 6b. Test Issue #175: Updating mapping target invalidates active leases for that voice channel
        let new_gen = Uuid::new_v4();
        store
            .record_companion_lease(RecordCompanionLeaseParams {
                guild_id,
                voice_channel_id: voice_id,
                text_channel_id: updated_text,
                user_id,
                generation: new_gen,
                allow_bits: 1024,
                deny_bits: 0,
            })
            .await
            .unwrap();

        let third_text = "333000000000000003";
        let third = store
            .upsert_companion_mapping(guild_id, voice_id, third_text, true, true)
            .await
            .unwrap();
        assert_eq!(
            third.id, created.id,
            "mapping ID must remain stable across updates"
        );
        assert_eq!(third.text_channel_id, third_text);
        assert!(third.enabled);

        let invalidated = store
            .get_companion_lease(guild_id, updated_text, user_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            invalidated.status, "revoke_pending",
            "updating mapping target must mark old lease revoke_pending (#175)"
        );

        let _ = store
            .delete_companion_lease(guild_id, updated_text, user_id)
            .await
            .unwrap();

        // 7. Delete mapping
        let deleted_mapping = store
            .delete_companion_mapping(guild_id, updated.id)
            .await
            .unwrap();
        assert!(deleted_mapping);
        assert!(
            store
                .list_companion_mappings(guild_id)
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn test_companion_channel_multi_guild_isolation_and_erasure() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_1 = "111000000000000001";
        let guild_2 = "111000000000000002";
        let voice_1 = "222000000000000001";
        let text_1 = "333000000000000001";
        let user_1 = "444000000000000001";

        let m1 = store
            .upsert_companion_mapping(guild_1, voice_1, text_1, true, true)
            .await
            .unwrap();
        let _l1 = store
            .record_companion_lease(RecordCompanionLeaseParams {
                guild_id: guild_1,
                voice_channel_id: voice_1,
                text_channel_id: text_1,
                user_id: user_1,
                generation: Uuid::new_v4(),
                allow_bits: 1024,
                deny_bits: 0,
            })
            .await
            .unwrap();

        // Guild 2 has empty mappings and leases
        assert!(
            store
                .list_companion_mappings(guild_2)
                .await
                .unwrap()
                .is_empty()
        );
        assert!(
            store
                .list_active_companion_leases(guild_2)
                .await
                .unwrap()
                .is_empty()
        );

        // Cross-guild deletion is rejected
        let del_cross = store
            .delete_companion_mapping(guild_2, m1.id)
            .await
            .unwrap();
        assert!(!del_cross);
        assert_eq!(
            store.list_companion_mappings(guild_1).await.unwrap().len(),
            1
        );

        // Erasure of user in guild 1 removes their lease
        let erasure = store.erase_guild_user_data(guild_1, user_1).await.unwrap();
        assert!(erasure.related_records_erased > 0);
        assert!(
            store
                .list_active_companion_leases(guild_1)
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn test_list_member_companion_leases_targeting_and_isolation() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_1 = "111000000000000001";
        let guild_2 = "111000000000000002";
        let user_a = "222000000000000001";
        let user_b = "222000000000000002";
        let user_c = "222000000000000003";

        // User A in Guild 1: 1 active lease + 1 pending revoke lease
        store
            .record_companion_lease(RecordCompanionLeaseParams {
                guild_id: guild_1,
                voice_channel_id: "333000000000000001",
                text_channel_id: "444000000000000001",
                user_id: user_a,
                generation: Uuid::new_v4(),
                allow_bits: 0,
                deny_bits: 0,
            })
            .await
            .unwrap();

        store
            .record_companion_lease(RecordCompanionLeaseParams {
                guild_id: guild_1,
                voice_channel_id: "333000000000000001",
                text_channel_id: "444000000000000002",
                user_id: user_a,
                generation: Uuid::new_v4(),
                allow_bits: 0,
                deny_bits: 0,
            })
            .await
            .unwrap();
        store
            .mark_companion_lease_revoke_pending(guild_1, "444000000000000002", user_a)
            .await
            .unwrap();

        // User B in Guild 1: 5 active leases
        for i in 10..15 {
            let text_chan = format!("4440000000000000{i}");
            store
                .record_companion_lease(RecordCompanionLeaseParams {
                    guild_id: guild_1,
                    voice_channel_id: "333000000000000001",
                    text_channel_id: &text_chan,
                    user_id: user_b,
                    generation: Uuid::new_v4(),
                    allow_bits: 0,
                    deny_bits: 0,
                })
                .await
                .unwrap();
        }

        // User A in Guild 2: 1 active lease
        store
            .record_companion_lease(RecordCompanionLeaseParams {
                guild_id: guild_2,
                voice_channel_id: "333000000000000002",
                text_channel_id: "444000000000000099",
                user_id: user_a,
                generation: Uuid::new_v4(),
                allow_bits: 0,
                deny_bits: 0,
            })
            .await
            .unwrap();

        // Query User A in Guild 1: must return exactly 2 leases (1 active, 1 pending revoke)
        let user_a_leases = store
            .list_member_companion_leases(guild_1, user_a)
            .await
            .expect("list_member_companion_leases for user A");
        assert_eq!(user_a_leases.len(), 2);
        assert!(
            user_a_leases
                .iter()
                .all(|l| l.user_id == user_a && l.guild_id == guild_1)
        );
        assert!(user_a_leases.iter().any(|l| l.status == "active"));
        assert!(user_a_leases.iter().any(|l| l.status == "revoke_pending"));

        // Query User B in Guild 1: must return exactly 5 leases for user B
        let user_b_leases = store
            .list_member_companion_leases(guild_1, user_b)
            .await
            .expect("list_member_companion_leases for user B");
        assert_eq!(user_b_leases.len(), 5);
        assert!(user_b_leases.iter().all(|l| l.user_id == user_b));

        // Query User C (no leases): must return empty list without error
        let user_c_leases = store
            .list_member_companion_leases(guild_1, user_c)
            .await
            .expect("list_member_companion_leases for user C");
        assert!(user_c_leases.is_empty());

        // Snowflake validation
        assert!(
            store
                .list_member_companion_leases("invalid", user_a)
                .await
                .is_err()
        );
        assert!(
            store
                .list_member_companion_leases(guild_1, "not-a-snowflake")
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn test_remove_member_snapshot_departure_and_isolation() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_1 = "111000000000000001";
        let guild_2 = "111000000000000002";
        let user_id = "444000000000000001";

        // Add member snapshot in guild 1 and guild 2
        store
            .upsert_member_snapshot(UpsertMemberSnapshotParams {
                guild_id: guild_1,
                user_id,
                username: "user444",
                global_name: Some("User Four"),
                nickname: Some("Four"),
                role_ids: &[],
                joined_at: Some(Timestamp::now()),
            })
            .await
            .unwrap();

        store
            .upsert_member_snapshot(UpsertMemberSnapshotParams {
                guild_id: guild_2,
                user_id,
                username: "user444",
                global_name: Some("User Four"),
                nickname: None,
                role_ids: &[],
                joined_at: Some(Timestamp::now()),
            })
            .await
            .unwrap();

        // Search in guild 1 finds the user
        let results = store
            .search_members(guild_1, &MemberSearchFilter::default())
            .await
            .unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].user_id, user_id);

        // Remove snapshot from guild 1 upon departure
        let removed = store
            .remove_member_snapshot(guild_1, user_id)
            .await
            .unwrap();
        assert!(removed);

        // Second removal is idempotent
        let removed_again = store
            .remove_member_snapshot(guild_1, user_id)
            .await
            .unwrap();
        assert!(!removed_again);

        // Search in guild 1 no longer returns the user
        let results_after = store
            .search_members(guild_1, &MemberSearchFilter::default())
            .await
            .unwrap();
        assert!(results_after.is_empty());

        // Snapshot in guild 2 remains intact
        let results_g2 = store
            .search_members(guild_2, &MemberSearchFilter::default())
            .await
            .unwrap();
        assert_eq!(results_g2.len(), 1);
    }

    #[tokio::test]
    async fn test_command_policy_storage_and_revision_lifecycle() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_1 = "100000000000000001";
        let guild_2 = "200000000000000002";
        let user_id = "300000000000000003";

        // Initial revision is 1
        assert_eq!(store.get_policy_revision(guild_1).await.unwrap(), 1);
        assert_eq!(store.get_policy_revision(guild_2).await.unwrap(), 1);

        let rule1 = CommandPolicyRule::new_user_rule(
            guild_1.to_string(),
            user_id.to_string(),
            crate::policy::PolicyResource::Command {
                module_id: "music".to_string(),
                command_name: "play".to_string(),
            },
            crate::policy::PolicyEffect::Deny,
            10,
            "admin".to_string(),
        )
        .unwrap();

        let rule2 = CommandPolicyRule::new_guild_rule(
            guild_1.to_string(),
            crate::policy::PolicyResource::Module {
                module_id: "music".to_string(),
            },
            crate::policy::PolicyEffect::Allow,
            0,
            "admin".to_string(),
        )
        .unwrap();

        // Upsert rule 1
        let saved1 = store.upsert_policy_rule(rule1.clone(), None).await.unwrap();
        assert_eq!(saved1.id, rule1.id);
        let rev = store.get_policy_revision(guild_1).await.unwrap();
        assert!(rev >= 2);

        // Upsert rule 2
        store.upsert_policy_rule(rule2.clone(), None).await.unwrap();

        // List rules: ordered by priority DESC (rule1 with priority 10 before rule2 with priority 0)
        let rules_g1 = store.list_policy_rules(guild_1).await.unwrap();
        assert_eq!(rules_g1.len(), 2);
        assert_eq!(rules_g1[0].id, rule1.id);
        assert_eq!(rules_g1[1].id, rule2.id);

        // Guild 2 has 0 rules (isolation)
        let rules_g2 = store.list_policy_rules(guild_2).await.unwrap();
        assert!(rules_g2.is_empty());

        // Delete rule 1
        let deleted = store
            .delete_policy_rule(guild_1, rule1.id, None)
            .await
            .unwrap();
        assert!(deleted);
        let rules_after_del = store.list_policy_rules(guild_1).await.unwrap();
        assert_eq!(rules_after_del.len(), 1);
        assert_eq!(rules_after_del[0].id, rule2.id);

        // Reset policies
        let reset_count = store.reset_policy_rules(guild_1, None).await.unwrap();
        assert_eq!(reset_count, 1);
        let rules_after_reset = store.list_policy_rules(guild_1).await.unwrap();
        assert!(rules_after_reset.is_empty());
    }

    #[tokio::test]
    async fn test_command_policy_cross_guild_upsert_isolation() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_a = "100000000000000001";
        let guild_b = "200000000000000002";
        let user_id = "300000000000000003";

        let rule_a = CommandPolicyRule::new_user_rule(
            guild_a.to_string(),
            user_id.to_string(),
            crate::policy::PolicyResource::Command {
                module_id: "music".to_string(),
                command_name: "play".to_string(),
            },
            crate::policy::PolicyEffect::Deny,
            10,
            "admin_a".to_string(),
        )
        .unwrap();

        let saved_a = store
            .upsert_policy_rule(rule_a.clone(), None)
            .await
            .unwrap();
        let rev_a_before = store.get_policy_revision(guild_a).await.unwrap();
        let rev_b_before = store.get_policy_revision(guild_b).await.unwrap();

        // Admin B attempts to upsert a rule with UUID belonging to guild A
        let mut malicious_b = rule_a.clone();
        malicious_b.guild_id = guild_b.to_string();
        malicious_b.created_by = "admin_b".to_string();
        malicious_b.effect = "allow".to_string();

        let res = store.upsert_policy_rule(malicious_b, None).await;
        assert!(res.is_err());
        assert!(
            res.unwrap_err()
                .to_string()
                .contains("belongs to another guild")
        );

        // Guild A's rule remains intact
        let rules_a = store.list_policy_rules(guild_a).await.unwrap();
        assert_eq!(rules_a.len(), 1);
        assert_eq!(rules_a[0].id, saved_a.id);
        assert_eq!(rules_a[0].effect, "deny");
        assert_eq!(rules_a[0].guild_id, guild_a);

        // Neither revision bumped
        assert_eq!(
            store.get_policy_revision(guild_a).await.unwrap(),
            rev_a_before
        );
        assert_eq!(
            store.get_policy_revision(guild_b).await.unwrap(),
            rev_b_before
        );
    }

    #[tokio::test]
    async fn test_command_policy_replace_atomic_and_validation() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_1 = "100000000000000001";
        let user_id = "300000000000000003";

        let initial_rule = CommandPolicyRule::new_user_rule(
            guild_1.to_string(),
            user_id.to_string(),
            crate::policy::PolicyResource::Command {
                module_id: "music".to_string(),
                command_name: "stop".to_string(),
            },
            crate::policy::PolicyEffect::Deny,
            5,
            "admin".to_string(),
        )
        .unwrap();

        store
            .upsert_policy_rule(initial_rule.clone(), None)
            .await
            .unwrap();
        let rev_before = store.get_policy_revision(guild_1).await.unwrap();

        // 1. Invalid rule in batch fails validation; existing rules preserved
        let mut invalid_rule = initial_rule.clone();
        invalid_rule.id = uuid::Uuid::new_v4();
        invalid_rule.effect = "invalid_effect".to_string();

        let res = store
            .replace_policy_rules(guild_1, Some(rev_before), vec![invalid_rule], None)
            .await;
        assert!(res.is_err());
        let rules = store.list_policy_rules(guild_1).await.unwrap();
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].id, initial_rule.id);

        // 2. Stale expected_revision fails with conflict; existing rules preserved
        let valid_new_rule = CommandPolicyRule::new_guild_rule(
            guild_1.to_string(),
            crate::policy::PolicyResource::Module {
                module_id: "moderation".to_string(),
            },
            crate::policy::PolicyEffect::Allow,
            0,
            "admin".to_string(),
        )
        .unwrap();

        let res_stale = store
            .replace_policy_rules(
                guild_1,
                Some(rev_before + 99),
                vec![valid_new_rule.clone()],
                None,
            )
            .await;
        assert!(res_stale.is_err());
        assert!(
            res_stale
                .unwrap_err()
                .to_string()
                .contains("Revision conflict")
        );

        let rules_after_conflict = store.list_policy_rules(guild_1).await.unwrap();
        assert_eq!(rules_after_conflict.len(), 1);
        assert_eq!(rules_after_conflict[0].id, initial_rule.id);

        // 3. Successful atomic replace with correct expected_revision
        let replaced = store
            .replace_policy_rules(
                guild_1,
                Some(rev_before),
                vec![valid_new_rule.clone()],
                None,
            )
            .await
            .unwrap();
        assert_eq!(replaced.len(), 1);
        assert_eq!(replaced[0].id, valid_new_rule.id);

        let rules_final = store.list_policy_rules(guild_1).await.unwrap();
        assert_eq!(rules_final.len(), 1);
        assert_eq!(rules_final[0].id, valid_new_rule.id);
        assert_eq!(
            store.get_policy_revision(guild_1).await.unwrap(),
            rev_before + 1
        );
    }

    #[tokio::test]
    async fn test_command_policy_atomic_audit_and_rollback_issue_399() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_1 = "100000000000000001";
        let guild_2 = "200000000000000002";
        let user_id = "300000000000000003";

        let rule1 = CommandPolicyRule::new_user_rule(
            guild_1.to_string(),
            user_id.to_string(),
            crate::policy::PolicyResource::Command {
                module_id: "music".to_string(),
                command_name: "play".to_string(),
            },
            crate::policy::PolicyEffect::Deny,
            10,
            "admin_1".to_string(),
        )
        .unwrap();

        // 1. Audit failure injection during upsert -> fails closed, no rule saved, revision not bumped, no audit
        store.inject_audit_failure(true);
        let rev_initial = store.get_policy_revision(guild_1).await.unwrap();
        let upsert_err = store
            .upsert_policy_rule(rule1.clone(), Some("actor_user"))
            .await;
        assert!(upsert_err.is_err());
        assert_eq!(
            store.get_policy_revision(guild_1).await.unwrap(),
            rev_initial
        );
        assert!(store.list_policy_rules(guild_1).await.unwrap().is_empty());
        assert!(
            store
                .list_audit_events(guild_1, 10)
                .await
                .unwrap()
                .is_empty()
        );

        // 2. Successful upsert when audit failure is disabled -> exactly 1 audit event
        store.inject_audit_failure(false);
        let saved1 = store
            .upsert_policy_rule(rule1.clone(), Some("actor_user"))
            .await
            .unwrap();
        assert_eq!(saved1.id, rule1.id);
        let rev_after_upsert = store.get_policy_revision(guild_1).await.unwrap();
        assert!(rev_after_upsert > rev_initial);

        let audits = store.list_audit_events(guild_1, 10).await.unwrap();
        assert_eq!(audits.len(), 1);
        assert_eq!(audits[0].module_id, "command_policies");
        assert_eq!(audits[0].event, "rule_upserted");
        assert_eq!(audits[0].actor_id.as_deref(), Some("actor_user"));
        assert_eq!(audits[0].data["rule_id"], saved1.id.to_string());
        assert_eq!(audits[0].data["effect"], "deny");

        // Isolation: guild_2 has no audit events
        assert!(
            store
                .list_audit_events(guild_2, 10)
                .await
                .unwrap()
                .is_empty()
        );

        // 3. Delete non-existent rule -> returns Ok(false), no revision bump, no audit emitted
        let del_non_existent = store
            .delete_policy_rule(guild_1, Uuid::new_v4(), Some("actor_user"))
            .await
            .unwrap();
        assert!(!del_non_existent);
        assert_eq!(
            store.get_policy_revision(guild_1).await.unwrap(),
            rev_after_upsert
        );
        assert_eq!(store.list_audit_events(guild_1, 10).await.unwrap().len(), 1);

        // 4. Audit failure injection during delete -> fails closed, rule remains, revision not bumped
        store.inject_audit_failure(true);
        let del_err = store
            .delete_policy_rule(guild_1, rule1.id, Some("actor_user"))
            .await;
        assert!(del_err.is_err());
        assert_eq!(
            store.get_policy_revision(guild_1).await.unwrap(),
            rev_after_upsert
        );
        let rules_intact = store.list_policy_rules(guild_1).await.unwrap();
        assert_eq!(rules_intact.len(), 1);
        assert_eq!(rules_intact[0].id, rule1.id);

        // 5. Successful delete -> exactly 2 audit events total (rule_upserted, rule_deleted)
        store.inject_audit_failure(false);
        let del_ok = store
            .delete_policy_rule(guild_1, rule1.id, Some("actor_user"))
            .await
            .unwrap();
        assert!(del_ok);
        let rev_after_del = store.get_policy_revision(guild_1).await.unwrap();
        assert!(rev_after_del > rev_after_upsert);
        assert!(store.list_policy_rules(guild_1).await.unwrap().is_empty());

        let audits_after_del = store.list_audit_events(guild_1, 10).await.unwrap();
        assert_eq!(audits_after_del.len(), 2);
        assert_eq!(audits_after_del[0].event, "rule_deleted");
        assert_eq!(audits_after_del[0].actor_id.as_deref(), Some("actor_user"));
        assert_eq!(audits_after_del[0].data["rule_id"], rule1.id.to_string());

        // Re-insert rule1 for reset testing
        let _ = store
            .upsert_policy_rule(rule1.clone(), Some("actor_user"))
            .await
            .unwrap();
        let rev_before_reset = store.get_policy_revision(guild_1).await.unwrap();

        // 6. Audit failure injection during reset -> fails closed, rules remain, revision unchanged
        store.inject_audit_failure(true);
        let reset_err = store.reset_policy_rules(guild_1, Some("actor_user")).await;
        assert!(reset_err.is_err());
        assert_eq!(
            store.get_policy_revision(guild_1).await.unwrap(),
            rev_before_reset
        );
        assert_eq!(store.list_policy_rules(guild_1).await.unwrap().len(), 1);

        // 7. Successful reset -> revision bumped, rules cleared, audit emitted
        store.inject_audit_failure(false);
        let reset_ok = store
            .reset_policy_rules(guild_1, Some("actor_user"))
            .await
            .unwrap();
        assert_eq!(reset_ok, 1);
        let rev_after_reset = store.get_policy_revision(guild_1).await.unwrap();
        assert!(rev_after_reset > rev_before_reset);
        assert!(store.list_policy_rules(guild_1).await.unwrap().is_empty());

        let audits_after_reset = store.list_audit_events(guild_1, 10).await.unwrap();
        assert_eq!(audits_after_reset[0].event, "rules_reset");
        assert_eq!(audits_after_reset[0].data["removed_count"], 1);

        // 8. Audit failure injection during replace -> fails closed, revision unchanged, rules unchanged
        let rule2 = CommandPolicyRule::new_guild_rule(
            guild_1.to_string(),
            crate::policy::PolicyResource::Module {
                module_id: "fun".to_string(),
            },
            crate::policy::PolicyEffect::Allow,
            0,
            "admin".to_string(),
        )
        .unwrap();

        store.inject_audit_failure(true);
        let replace_err = store
            .replace_policy_rules(
                guild_1,
                Some(rev_after_reset),
                vec![rule2.clone()],
                Some("importer"),
            )
            .await;
        assert!(replace_err.is_err());
        assert_eq!(
            store.get_policy_revision(guild_1).await.unwrap(),
            rev_after_reset
        );
        assert!(store.list_policy_rules(guild_1).await.unwrap().is_empty());

        // 9. Successful replace -> revision bumped, new rules inserted, audit emitted
        store.inject_audit_failure(false);
        let replaced = store
            .replace_policy_rules(
                guild_1,
                Some(rev_after_reset),
                vec![rule2.clone()],
                Some("importer"),
            )
            .await
            .unwrap();
        assert_eq!(replaced.len(), 1);
        assert_eq!(replaced[0].id, rule2.id);
        let rev_after_replace = store.get_policy_revision(guild_1).await.unwrap();
        assert!(rev_after_replace > rev_after_reset);

        let final_rules = store.list_policy_rules(guild_1).await.unwrap();
        assert_eq!(final_rules.len(), 1);
        assert_eq!(final_rules[0].id, rule2.id);

        let audits_final = store.list_audit_events(guild_1, 10).await.unwrap();
        assert_eq!(audits_final[0].event, "rules_imported");
        assert_eq!(audits_final[0].actor_id.as_deref(), Some("importer"));
        assert_eq!(audits_final[0].data["imported_count"], 1);
    }

    #[tokio::test]
    async fn test_moderator_duty_storage_lifecycle_and_isolation() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_1 = "100000000000000001";
        let guild_2 = "200000000000000002";
        let user_id = "300000000000000003";

        // Initial settings is None
        assert!(store.get_duty_settings(guild_1).await.unwrap().is_none());

        // Upsert settings
        let settings = ModeratorDutySettings {
            guild_id: guild_1.to_string(),
            staff_role_id: Some("400000000000000001".to_string()),
            on_call_role_id: Some("500000000000000001".to_string()),
            max_override_duration_mins: 720,
            fallback_channel_id: Some("600000000000000001".to_string()),
            updated_at: Timestamp::now(),
            role_authorized_by_user_id: None,
            version: 0,
        };
        let saved_settings = store.upsert_duty_settings(settings).await.unwrap();
        assert_eq!(saved_settings.max_override_duration_mins, 720);

        // Settings in G2 remains None (isolation)
        assert!(store.get_duty_settings(guild_2).await.unwrap().is_none());

        // Upsert profile
        let profile = ModeratorDutyProfile::new(
            guild_1.to_string(),
            user_id.to_string(),
            "Europe/Berlin".to_string(),
            RecurringSchedule::default(),
        )
        .unwrap();
        let saved_profile = store.upsert_duty_profile(profile).await.unwrap();
        assert_eq!(saved_profile.version, 1);

        // Fetch profile
        let fetched = store
            .get_duty_profile(guild_1, user_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(fetched.timezone, "Europe/Berlin");

        // G2 has 0 profiles
        assert!(store.list_duty_profiles(guild_2).await.unwrap().is_empty());

        // Upsert state
        let state = ModeratorDutyState {
            guild_id: guild_1.to_string(),
            user_id: user_id.to_string(),
            expected_on_call: true,
            state_generation: 0,
            last_reconciled_at: Some(Timestamp::now()),
            last_error: None,
        };
        let saved_state = store.upsert_duty_state(state).await.unwrap();
        assert_eq!(saved_state.state_generation, 1);
        assert!(saved_state.expected_on_call);

        // Delete profile
        let deleted = store.delete_duty_profile(guild_1, user_id).await.unwrap();
        assert!(deleted);
        assert!(
            store
                .get_duty_profile(guild_1, user_id)
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            store
                .get_duty_state(guild_1, user_id)
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn test_memorystore_upsert_parity_github_twitch_kick_youtube() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_id = "100000000000000001";

        // 1. GitHub DevOps mapping UPSERT parity
        let id1 = Uuid::new_v4();
        let created_at1 = Timestamp::now() - SignedDuration::from_hours(2);
        let mapping1 = GitHubDevopsMapping {
            id: id1,
            guild_id: guild_id.to_string(),
            repo_full_name: "MyOrg/MyRepo".to_string(),
            thread_channel_id: "chan_1".to_string(),
            issue_or_pr_number: 42,
            discord_thread_id: "thread_A".to_string(),
            last_status: "opened".to_string(),
            created_at: created_at1,
        };
        let res1 = store.upsert_github_devops_mapping(mapping1).await.unwrap();
        assert_eq!(res1.id, id1);
        assert_eq!(res1.discord_thread_id, "thread_A");

        let id2 = Uuid::new_v4();
        let mapping2 = GitHubDevopsMapping {
            id: id2,
            guild_id: guild_id.to_string(),
            repo_full_name: "myorg/myrepo".to_string(), // case insensitive match
            thread_channel_id: "chan_2".to_string(),
            issue_or_pr_number: 42,
            discord_thread_id: "thread_B".to_string(),
            last_status: "closed".to_string(),
            created_at: Timestamp::now(),
        };
        let res2 = store.upsert_github_devops_mapping(mapping2).await.unwrap();
        // ID and created_at must be preserved from first insert
        assert_eq!(res2.id, id1);
        assert_eq!(res2.created_at, created_at1);
        assert_eq!(res2.discord_thread_id, "thread_B");
        assert_eq!(res2.last_status, "closed");

        let fetched_github = store
            .get_github_devops_mapping(guild_id, "MYORG/MYREPO", 42)
            .await
            .unwrap()
            .expect("should find updated mapping");
        assert_eq!(fetched_github.id, id1);
        assert_eq!(fetched_github.discord_thread_id, "thread_B");

        // 2. Twitch Subscription UPSERT parity
        let twitch_id1 = Uuid::new_v4();
        let twitch_created1 = Timestamp::now() - SignedDuration::from_hours(1);
        let twitch1 = TwitchStreamSubscription {
            id: twitch_id1,
            guild_id: guild_id.to_string(),
            streamer_login: "GamerPro".to_string(),
            streamer_id: "twitch_101".to_string(),
            discord_channel_id: "chan_twitch".to_string(),
            live_role_id: None,
            last_message_id: None,
            is_live: false,
            last_title: None,
            last_game: None,
            created_at: twitch_created1,
        };
        let t_res1 = store.upsert_twitch_subscription(twitch1).await.unwrap();
        assert_eq!(t_res1.id, twitch_id1);

        let twitch2 = TwitchStreamSubscription {
            id: Uuid::new_v4(),
            guild_id: guild_id.to_string(),
            streamer_login: "gamerpro".to_string(),
            streamer_id: "twitch_101".to_string(),
            discord_channel_id: "chan_twitch_2".to_string(),
            live_role_id: Some("role_live".to_string()),
            last_message_id: Some("msg_999".to_string()),
            is_live: true,
            last_title: Some("Streaming Rust Bot".to_string()),
            last_game: Some("Rust".to_string()),
            created_at: Timestamp::now(),
        };
        let t_res2 = store.upsert_twitch_subscription(twitch2).await.unwrap();
        assert_eq!(t_res2.id, twitch_id1);
        assert_eq!(t_res2.created_at, twitch_created1);
        assert!(t_res2.is_live);
        assert_eq!(t_res2.last_title.as_deref(), Some("Streaming Rust Bot"));

        let fetched_twitch = store
            .get_twitch_subscription(guild_id, "GAMERPRO")
            .await
            .unwrap()
            .expect("should find twitch sub");
        assert_eq!(fetched_twitch.id, twitch_id1);
        assert!(fetched_twitch.is_live);

        // 3. Kick Subscription UPSERT parity
        let kick_id1 = Uuid::new_v4();
        let kick_created1 = Timestamp::now() - SignedDuration::from_hours(1);
        let kick1 = KickStreamSubscription {
            id: kick_id1,
            guild_id: guild_id.to_string(),
            slug: "FastPlayer".to_string(),
            channel_id: "kick_chan_1".to_string(),
            discord_channel_id: "disc_chan_1".to_string(),
            live_role_id: None,
            last_message_id: None,
            is_live: false,
            created_at: kick_created1,
        };
        let k_res1 = store.upsert_kick_subscription(kick1).await.unwrap();
        assert_eq!(k_res1.id, kick_id1);

        let kick2 = KickStreamSubscription {
            id: Uuid::new_v4(),
            guild_id: guild_id.to_string(),
            slug: "fastplayer".to_string(),
            channel_id: "kick_chan_1".to_string(),
            discord_channel_id: "disc_chan_2".to_string(),
            live_role_id: Some("role_kick".to_string()),
            last_message_id: Some("msg_kick_1".to_string()),
            is_live: true,
            created_at: Timestamp::now(),
        };
        let k_res2 = store.upsert_kick_subscription(kick2).await.unwrap();
        assert_eq!(k_res2.id, kick_id1);
        assert_eq!(k_res2.created_at, kick_created1);
        assert!(k_res2.is_live);

        let fetched_kick = store
            .get_kick_subscription(guild_id, "FASTPLAYER")
            .await
            .unwrap()
            .expect("should find kick sub");
        assert_eq!(fetched_kick.id, kick_id1);
        assert!(fetched_kick.is_live);

        // 4. YouTube Subscription UPSERT parity
        let yt_id1 = Uuid::new_v4();
        let yt_created1 = Timestamp::now() - SignedDuration::from_hours(1);
        let yt1 = YouTubeChannelSubscription {
            id: yt_id1,
            guild_id: guild_id.to_string(),
            channel_id: "UC_CHANNEL_123".to_string(),
            channel_title: "Tech Channel".to_string(),
            discord_channel_id: "disc_yt_1".to_string(),
            last_video_id: None,
            created_at: yt_created1,
        };
        let yt_res1 = store.upsert_youtube_subscription(yt1).await.unwrap();
        assert_eq!(yt_res1.id, yt_id1);

        let yt2 = YouTubeChannelSubscription {
            id: Uuid::new_v4(),
            guild_id: guild_id.to_string(),
            channel_id: "UC_CHANNEL_123".to_string(),
            channel_title: "Tech Channel Updated".to_string(),
            discord_channel_id: "disc_yt_2".to_string(),
            last_video_id: Some("vid_abc".to_string()),
            created_at: Timestamp::now(),
        };
        let yt_res2 = store.upsert_youtube_subscription(yt2).await.unwrap();
        assert_eq!(yt_res2.id, yt_id1);
        assert_eq!(yt_res2.created_at, yt_created1);
        assert_eq!(yt_res2.last_video_id.as_deref(), Some("vid_abc"));

        let fetched_yt = store
            .get_youtube_subscription(guild_id, "UC_CHANNEL_123")
            .await
            .unwrap()
            .expect("should find youtube sub");
        assert_eq!(fetched_yt.id, yt_id1);
        assert_eq!(fetched_yt.channel_title, "Tech Channel Updated");
    }

    #[tokio::test]
    async fn test_batch_upsert_companion_mappings_quota_and_atomicity() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_id = "100000000000000001";

        // 1. Batch of 51 mappings must fail and insert NOTHING (atomicity + quota)
        let mut over_limit_items = Vec::new();
        for i in 1..=51 {
            over_limit_items.push(CompanionMappingItem {
                voice_channel_id: format!("1000000000000000{:02}", i),
                text_channel_id: format!("2000000000000000{:02}", i),
                allow_send_messages: true,
                allow_read_history: true,
                enabled: true,
            });
        }
        let res_over = store
            .batch_upsert_companion_mappings(guild_id, &over_limit_items)
            .await;
        assert!(res_over.is_err());
        assert!(res_over.unwrap_err().to_string().contains("limit reached"));
        assert_eq!(
            store.list_companion_mappings(guild_id).await.unwrap().len(),
            0
        );

        // 2. Batch with 1 valid and 1 invalid item (voice == text) must fail with 0 inserts
        let mixed_items = vec![
            CompanionMappingItem {
                voice_channel_id: "100000000000000099".to_string(),
                text_channel_id: "200000000000000099".to_string(),
                allow_send_messages: true,
                allow_read_history: true,
                enabled: true,
            },
            CompanionMappingItem {
                voice_channel_id: "100000000000000088".to_string(),
                text_channel_id: "100000000000000088".to_string(), // invalid: same
                allow_send_messages: true,
                allow_read_history: true,
                enabled: true,
            },
        ];
        let res_mixed = store
            .batch_upsert_companion_mappings(guild_id, &mixed_items)
            .await;
        assert!(res_mixed.is_err());
        assert_eq!(
            store.list_companion_mappings(guild_id).await.unwrap().len(),
            0
        );

        // 3. Batch of exactly 50 mappings must succeed
        let exact_50_items: Vec<CompanionMappingItem> = over_limit_items[..50].to_vec();
        let res_50 = store
            .batch_upsert_companion_mappings(guild_id, &exact_50_items)
            .await
            .expect("50 mappings should succeed");
        assert_eq!(res_50.len(), 50);
        assert_eq!(
            store.list_companion_mappings(guild_id).await.unwrap().len(),
            50
        );

        // 4. Updating an existing voice channel within 50 mappings succeeds
        let update_item = vec![CompanionMappingItem {
            voice_channel_id: "100000000000000001".to_string(),
            text_channel_id: "200000000000000099".to_string(),
            allow_send_messages: false,
            allow_read_history: true,
            enabled: true,
        }];
        let res_update = store
            .batch_upsert_companion_mappings(guild_id, &update_item)
            .await
            .expect("updating existing mapping should succeed");
        assert_eq!(res_update.len(), 1);
        assert_eq!(
            store.list_companion_mappings(guild_id).await.unwrap().len(),
            50
        );

        // 5. Adding 1 new mapping when 50 exist must fail
        let new_item = vec![CompanionMappingItem {
            voice_channel_id: "100000000000000051".to_string(),
            text_channel_id: "200000000000000051".to_string(),
            allow_send_messages: true,
            allow_read_history: true,
            enabled: true,
        }];
        let res_51st = store
            .batch_upsert_companion_mappings(guild_id, &new_item)
            .await;
        assert!(res_51st.is_err());
        assert_eq!(
            store.list_companion_mappings(guild_id).await.unwrap().len(),
            50
        );

        // 6. Batch with duplicate voice_channel_id must be rejected (Issue #215)
        let dup_items = vec![
            CompanionMappingItem {
                voice_channel_id: "100000000000000077".to_string(),
                text_channel_id: "200000000000000077".to_string(),
                allow_send_messages: true,
                allow_read_history: true,
                enabled: true,
            },
            CompanionMappingItem {
                voice_channel_id: "100000000000000077".to_string(),
                text_channel_id: "200000000000000078".to_string(),
                allow_send_messages: true,
                allow_read_history: true,
                enabled: true,
            },
        ];
        let res_dup = store
            .batch_upsert_companion_mappings(guild_id, &dup_items)
            .await;
        assert!(res_dup.is_err());
        assert!(
            res_dup
                .unwrap_err()
                .to_string()
                .contains("Duplicate voice_channel_id")
        );

        // 7. Batch with >50 items all having same voice_channel_id must fail on length quota
        let mut dup_51_items = Vec::new();
        for i in 0..51 {
            dup_51_items.push(CompanionMappingItem {
                voice_channel_id: "100000000000000088".to_string(),
                text_channel_id: format!("20000000000000{:04}", i),
                allow_send_messages: true,
                allow_read_history: true,
                enabled: true,
            });
        }
        let res_dup_51 = store
            .batch_upsert_companion_mappings(guild_id, &dup_51_items)
            .await;
        assert!(res_dup_51.is_err());
        assert_eq!(
            store.list_companion_mappings(guild_id).await.unwrap().len(),
            50
        );
    }

    #[tokio::test]
    async fn test_check_and_record_event_dedupe_atomic_single_winner_and_case_insensitive() {
        let store = Storage::Memory(MemoryStore::default());

        // 1. Case-insensitivity check
        let first = store
            .check_and_record_event_dedupe("GitHub", "evt-12345")
            .await
            .expect("dedupe check");
        assert!(first);

        let second = store
            .check_and_record_event_dedupe("github", "evt-12345")
            .await
            .expect("dedupe check");
        assert!(
            !second,
            "Different case of provider must be recognized as duplicate"
        );

        let third = store
            .check_and_record_event_dedupe("GITHUB", "evt-12345")
            .await
            .expect("dedupe check");
        assert!(!third, "Uppercase provider must be recognized as duplicate");

        // 2. High-concurrency race condition test
        for round in 0..50 {
            let event_id = format!("round-event-{round}");
            let gate = std::sync::Arc::new(tokio::sync::Barrier::new(16));
            let mut handles = Vec::new();

            for thread_idx in 0..16 {
                let store = store.clone();
                let gate = gate.clone();
                let event_id = event_id.clone();
                let provider = if thread_idx % 2 == 0 {
                    "GitHub"
                } else {
                    "github"
                };

                handles.push(tokio::spawn(async move {
                    gate.wait().await;
                    store
                        .check_and_record_event_dedupe(provider, &event_id)
                        .await
                        .expect("check dedupe")
                }));
            }

            let mut true_count = 0;
            for h in handles {
                if h.await.unwrap() {
                    true_count += 1;
                }
            }

            assert_eq!(
                true_count, 1,
                "Exactly one worker must win deduplication for event {event_id}"
            );
        }
    }

    #[tokio::test]
    async fn test_game_link_lifecycle_ttl_and_upsert_parity() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_id = "111222333444555666";
        let user_id = "user_777";
        let platform = "steam";

        // 1. Create game link with verification code
        let link1 = store
            .create_game_link(
                guild_id,
                user_id,
                platform,
                "steam_id_1",
                Some("code_alpha"),
            )
            .await
            .expect("create game link");
        assert!(!link1.verified);
        assert_eq!(link1.verification_code.as_deref(), Some("code_alpha"));

        // 2. Wrong code fails
        let wrong_code = store
            .verify_game_link(guild_id, user_id, platform, "wrong_code")
            .await
            .expect("verify game link");
        assert!(!wrong_code);

        // 3. Re-issuing challenge for same (guild_id, user_id, platform) updates code and resets TTL
        let link2 = store
            .create_game_link(guild_id, user_id, platform, "steam_id_1", Some("code_beta"))
            .await
            .expect("re-create game link");
        assert!(!link2.verified);
        assert_eq!(link2.verification_code.as_deref(), Some("code_beta"));

        // Old code is invalidated
        let old_code_verify = store
            .verify_game_link(guild_id, user_id, platform, "code_alpha")
            .await
            .expect("verify old code");
        assert!(!old_code_verify);

        // Cross-guild check fails
        let cross_guild_verify = store
            .verify_game_link("other_guild", user_id, platform, "code_beta")
            .await
            .expect("verify cross guild");
        assert!(!cross_guild_verify);

        // Cross-user check fails
        let cross_user_verify = store
            .verify_game_link(guild_id, "other_user", platform, "code_beta")
            .await
            .expect("verify cross user");
        assert!(!cross_user_verify);

        // 4. Correct code succeeds
        let valid_verify = store
            .verify_game_link(guild_id, user_id, platform, "code_beta")
            .await
            .expect("verify valid code");
        assert!(valid_verify);

        // 5. Code is invalidated after successful verification (cannot be re-used)
        let replay_verify = store
            .verify_game_link(guild_id, user_id, platform, "code_beta")
            .await
            .expect("verify replay");
        assert!(!replay_verify);

        // Verify link state
        let links = store
            .get_game_links(guild_id, user_id)
            .await
            .expect("get game links");
        assert_eq!(links.len(), 1);
        assert!(links[0].verified);
        assert!(links[0].verification_code.is_none());
    }

    #[tokio::test]
    async fn test_game_link_concurrent_upsert_single_winner() {
        let store = std::sync::Arc::new(Storage::Memory(MemoryStore::default()));
        let guild_id = "111222333444555666";
        let user_id = "user_999";
        let platform = "steam";

        let mut handles = Vec::new();
        for i in 0..64 {
            let store_clone = std::sync::Arc::clone(&store);
            let code = format!("code_{i}");
            handles.push(tokio::spawn(async move {
                store_clone
                    .create_game_link(guild_id, user_id, platform, "account_1", Some(&code))
                    .await
                    .expect("create game link concurrent")
            }));
        }

        let mut issued_codes = Vec::new();
        for handle in handles {
            let link = handle.await.expect("join handle");
            if let Some(code) = link.verification_code {
                issued_codes.push(code);
            }
        }

        // Must be exactly one record stored for this (guild_id, user_id, platform)
        let links = store
            .get_game_links(guild_id, user_id)
            .await
            .expect("get game links");
        assert_eq!(
            links.len(),
            1,
            "There must be exactly 1 link stored despite 64 concurrent upserts"
        );

        let surviving_code = links[0]
            .verification_code
            .as_deref()
            .expect("active code exists")
            .to_string();

        // Exactly one valid code works, all other 63 codes fail
        let mut success_count = 0;
        for code in issued_codes {
            let ok = store
                .verify_game_link(guild_id, user_id, platform, &code)
                .await
                .expect("verify code");
            if ok {
                success_count += 1;
                assert_eq!(code, surviving_code);
            }
        }
        assert_eq!(
            success_count, 1,
            "Only the surviving link's code should verify successfully"
        );
    }

    #[tokio::test]
    async fn test_steam_lfg_quota_and_retention_janitor() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_id = "111222333444555666";
        let author_id = "author_123";

        // Create 3 active posts
        for i in 0..3 {
            store
                .create_steam_lfg_post(SteamLfgPost {
                    id: Uuid::new_v4(),
                    guild_id: guild_id.to_string(),
                    author_id: author_id.to_string(),
                    game_id: format!("game_{i}"),
                    game_name: "Test Game".to_string(),
                    description: "Looking for group".to_string(),
                    max_players: 4,
                    current_players: serde_json::json!([author_id]),
                    expires_at: Timestamp::now() + SignedDuration::from_hours(1),
                    created_at: Timestamp::now(),
                })
                .await
                .expect("create active post");
        }

        // Create 2 expired posts (expired 10 days ago)
        for i in 0..2 {
            store
                .create_steam_lfg_post(SteamLfgPost {
                    id: Uuid::new_v4(),
                    guild_id: guild_id.to_string(),
                    author_id: author_id.to_string(),
                    game_id: format!("old_game_{i}"),
                    game_name: "Old Game".to_string(),
                    description: "Old group".to_string(),
                    max_players: 4,
                    current_players: serde_json::json!([author_id]),
                    expires_at: Timestamp::now() - days(10),
                    created_at: Timestamp::now() - days(11),
                })
                .await
                .expect("create expired post");
        }

        // Active count must be exactly 3
        let active_user = store
            .count_active_steam_lfg_posts(guild_id, author_id)
            .await
            .expect("count active user");
        assert_eq!(active_user, 3);

        let active_guild = store
            .count_active_steam_lfg_posts_guild(guild_id)
            .await
            .expect("count active guild");
        assert_eq!(active_guild, 3);

        // Run janitor with 7-day cutoff: should prune the 2 posts expired 10 days ago
        let cutoff = Timestamp::now() - days(7);
        let pruned = store
            .prune_steam_lfg_posts(cutoff)
            .await
            .expect("prune lfg");
        assert_eq!(pruned, 2);

        // Active posts still intact
        let active_after = store
            .count_active_steam_lfg_posts(guild_id, author_id)
            .await
            .expect("count active after prune");
        assert_eq!(active_after, 3);
    }

    #[tokio::test]
    async fn test_steam_lfg_input_validation_and_normalization_issue_403() {
        let store = Storage::Memory(MemoryStore::default());

        // 1. Trimming and valid normalization (including optional empty description & newlines in description)
        let norm = SteamLfgInput {
            game_id: "  730  ",
            game_name: "  Counter-Strike 2  ",
            description: "  Line 1\nLine 2\tOK  ",
        }
        .validate_normalize()
        .expect("valid padded LFG input");
        assert_eq!(norm.game_id, "730");
        assert_eq!(norm.game_name, "Counter-Strike 2");
        assert_eq!(norm.description, "Line 1\nLine 2\tOK");

        let empty_desc = SteamLfgInput {
            game_id: "poe2",
            game_name: "Path of Exile 2",
            description: "   ",
        }
        .validate_normalize()
        .expect("whitespace description normalizes to empty string");
        assert_eq!(empty_desc.description, "");

        // 2. Empty or whitespace-only game_id / game_name rejected
        for bad_id in ["", "   ", "\t", "game 1", "730\n", "730\0", "\x1b[31m730"] {
            assert!(
                SteamLfgInput {
                    game_id: bad_id,
                    game_name: "Valid Name",
                    description: "Valid desc",
                }
                .validate_normalize()
                .is_err(),
                "expected error for game_id={bad_id:?}"
            );
        }

        for bad_name in ["", "   ", "CS2\n", "CS2\0", "CS2\x07"] {
            assert!(
                SteamLfgInput {
                    game_id: "730",
                    game_name: bad_name,
                    description: "Valid desc",
                }
                .validate_normalize()
                .is_err(),
                "expected error for game_name={bad_name:?}"
            );
        }

        for bad_desc in ["bad\0null", "ansi\x1b[31mred"] {
            assert!(
                SteamLfgInput {
                    game_id: "730",
                    game_name: "CS2",
                    description: bad_desc,
                }
                .validate_normalize()
                .is_err(),
                "expected error for description={bad_desc:?}"
            );
        }

        // 3. Exact boundaries for ASCII and 4-byte UTF-8 characters (🎮)
        let max_id_ascii = "a".repeat(MAX_STEAM_LFG_GAME_ID_CHARS);
        let max_id_utf8 = "🎮".repeat(MAX_STEAM_LFG_GAME_ID_CHARS);
        let over_id = "🎮".repeat(MAX_STEAM_LFG_GAME_ID_CHARS + 1);
        assert!(
            SteamLfgInput {
                game_id: &max_id_ascii,
                game_name: "Valid",
                description: "",
            }
            .validate_normalize()
            .is_ok()
        );
        assert!(
            SteamLfgInput {
                game_id: &max_id_utf8,
                game_name: "Valid",
                description: "",
            }
            .validate_normalize()
            .is_ok()
        );
        assert!(
            SteamLfgInput {
                game_id: &over_id,
                game_name: "Valid",
                description: "",
            }
            .validate_normalize()
            .is_err()
        );

        let max_name_utf8 = "ą".repeat(MAX_STEAM_LFG_GAME_NAME_CHARS);
        let over_name_utf8 = "ą".repeat(MAX_STEAM_LFG_GAME_NAME_CHARS + 1);
        assert!(
            SteamLfgInput {
                game_id: "730",
                game_name: &max_name_utf8,
                description: "",
            }
            .validate_normalize()
            .is_ok()
        );
        assert!(
            SteamLfgInput {
                game_id: "730",
                game_name: &over_name_utf8,
                description: "",
            }
            .validate_normalize()
            .is_err()
        );

        let max_desc_utf8 = "🎮".repeat(MAX_STEAM_LFG_DESCRIPTION_CHARS);
        let over_desc_utf8 = "🎮".repeat(MAX_STEAM_LFG_DESCRIPTION_CHARS + 1);
        assert!(
            SteamLfgInput {
                game_id: "730",
                game_name: "CS2",
                description: &max_desc_utf8,
            }
            .validate_normalize()
            .is_ok()
        );
        assert!(
            SteamLfgInput {
                game_id: "730",
                game_name: "CS2",
                description: &over_desc_utf8,
            }
            .validate_normalize()
            .is_err()
        );

        // Oversized ~512 KiB description must fail fast
        let huge_desc = "x".repeat(512 * 1024);
        assert!(
            SteamLfgInput {
                game_id: "730",
                game_name: "CS2",
                description: &huge_desc,
            }
            .validate_normalize()
            .is_err()
        );

        // 4. Storage layer enforces validation & normalization directly (cannot bypass HTTP)
        let direct_bad = store
            .create_steam_lfg_post(SteamLfgPost {
                id: Uuid::new_v4(),
                guild_id: "111222333444555666".to_string(),
                author_id: "author_123".to_string(),
                game_id: "   ".to_string(),
                game_name: "CS2".to_string(),
                description: "desc".to_string(),
                max_players: 5,
                current_players: serde_json::json!(["author_123"]),
                expires_at: Timestamp::now() + SignedDuration::from_hours(1),
                created_at: Timestamp::now(),
            })
            .await;
        assert!(direct_bad.is_err());

        let direct_padded = store
            .create_steam_lfg_post(SteamLfgPost {
                id: Uuid::new_v4(),
                guild_id: "111222333444555666".to_string(),
                author_id: "author_123".to_string(),
                game_id: "  730  ".to_string(),
                game_name: "  Counter-Strike 2  ".to_string(),
                description: "  Ready to queue  ".to_string(),
                max_players: 5,
                current_players: serde_json::json!(["author_123"]),
                expires_at: Timestamp::now() + SignedDuration::from_hours(1),
                created_at: Timestamp::now(),
            })
            .await
            .expect("storage normalizes valid padded post");
        assert_eq!(direct_padded.game_id, "730");
        assert_eq!(direct_padded.game_name, "Counter-Strike 2");
        assert_eq!(direct_padded.description, "Ready to queue");
        assert!(
            direct_padded.game_id.len()
                + direct_padded.game_name.len()
                + direct_padded.description.len()
                <= MAX_STEAM_LFG_TEXT_PAYLOAD_BYTES
        );
    }

    #[tokio::test]
    async fn test_companion_mapping_enabled_semantics_and_lease_invalidation() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_id = "888000000000000001";
        let voice_active = "888000000000000010";
        let text_active = "888000000000000011";
        let voice_disabled = "888000000000000020";
        let text_disabled = "888000000000000021";
        let user_id = "999000000000000001";

        // 1. Insert two mappings: one enabled, one disabled
        let items = vec![
            CompanionMappingItem::new(voice_active, text_active, true, true),
            CompanionMappingItem::new(voice_disabled, text_disabled, true, true)
                .with_enabled(false),
        ];

        let saved = store
            .batch_upsert_companion_mappings(guild_id, &items)
            .await
            .expect("batch upsert companion mappings");
        assert_eq!(saved.len(), 2);

        // 2. list_companion_mappings returns both mappings with their respective enabled flag
        let list = store
            .list_companion_mappings(guild_id)
            .await
            .expect("list companion mappings");
        let active_map = list
            .iter()
            .find(|m| m.voice_channel_id == voice_active)
            .unwrap();
        assert!(active_map.enabled);
        let disabled_map = list
            .iter()
            .find(|m| m.voice_channel_id == voice_disabled)
            .unwrap();
        assert!(!disabled_map.enabled);

        // 3. get_companion_mapping_by_voice preserves model enabled field
        let by_voice_disabled = store
            .get_companion_mapping_by_voice(guild_id, voice_disabled)
            .await
            .expect("get companion mapping")
            .expect("mapping exists");
        assert!(!by_voice_disabled.enabled);

        // 4. Create active lease for voice_active
        let generation_id = Uuid::new_v4();
        store
            .record_companion_lease(RecordCompanionLeaseParams {
                guild_id,
                voice_channel_id: voice_active,
                text_channel_id: text_active,
                user_id,
                generation: generation_id,
                allow_bits: 1024,
                deny_bits: 0,
            })
            .await
            .expect("record companion lease");

        let leases_before = store
            .list_member_companion_leases(guild_id, user_id)
            .await
            .expect("list member leases");
        assert_eq!(leases_before.len(), 1);
        assert_eq!(leases_before[0].status, "active");

        // 5. Deactivate mapping (enabled -> false) must automatically mark active lease as revoke_pending (#262)
        let disable_item = vec![
            CompanionMappingItem::new(voice_active, text_active, true, true).with_enabled(false),
        ];
        store
            .batch_upsert_companion_mappings(guild_id, &disable_item)
            .await
            .expect("disable active mapping");

        let leases_after = store
            .list_member_companion_leases(guild_id, user_id)
            .await
            .expect("list member leases after disable");
        assert_eq!(leases_after.len(), 1);
        assert_eq!(leases_after[0].status, "revoke_pending");
        assert!(leases_after[0].next_attempt_at.is_some());
    }

    #[tokio::test]
    async fn test_giveaway_finish_and_reroll_storage_lifecycle() {
        let store = Storage::memory();
        let guild_id = "test_guild_giveaway";

        // 1. Create giveaway
        let ga = store
            .create_giveaway(
                guild_id,
                "chan_1",
                "Grand Prize",
                1,
                Timestamp::now() + SignedDuration::from_hours(1),
            )
            .await
            .expect("create giveaway");
        assert!(!ga.ended);

        // 2. Reroll before finish must fail (Issue #265)
        let early_reroll = store.reroll_giveaway(ga.id).await;
        assert!(early_reroll.is_err());
        assert!(
            early_reroll
                .unwrap_err()
                .to_string()
                .contains("Giveaway is still active")
        );

        // 3. Add participants
        assert!(store.join_giveaway(ga.id, "user_alpha").await.unwrap());
        assert!(store.join_giveaway(ga.id, "user_beta").await.unwrap());

        // 4. Finish giveaway
        let winners = store.finish_giveaway(ga.id).await.expect("finish giveaway");
        assert_eq!(winners.len(), 1);
        let first_winner = winners[0].clone();
        assert!(first_winner == "user_alpha" || first_winner == "user_beta");

        let ga_ended = store.get_giveaway(ga.id).await.unwrap().unwrap();
        assert!(ga_ended.ended);

        // 5. Finish again is idempotent
        let winners_again = store
            .finish_giveaway(ga.id)
            .await
            .expect("finish giveaway again");
        assert_eq!(winners_again, vec![first_winner.clone()]);

        // 6. Reroll on finished giveaway replaces previous winner
        let rerolled = store
            .reroll_giveaway(ga.id)
            .await
            .expect("reroll finished giveaway");
        assert_eq!(rerolled.len(), 1);
        assert_ne!(rerolled[0], first_winner);

        // 7. Giveaway with no participants
        let empty_ga = store
            .create_giveaway(
                guild_id,
                "chan_1",
                "Empty Prize",
                1,
                Timestamp::now() + SignedDuration::from_hours(1),
            )
            .await
            .unwrap();
        let empty_winners = store.finish_giveaway(empty_ga.id).await.unwrap();
        assert!(empty_winners.is_empty());

        let empty_reroll = store.reroll_giveaway(empty_ga.id).await;
        assert!(empty_reroll.is_err());
        assert!(
            empty_reroll
                .unwrap_err()
                .to_string()
                .contains("has no participants")
        );

        // 8. Automated expiration finish (Issue #270)
        let expired_ga = store
            .create_giveaway(
                guild_id,
                "chan_1",
                "Expired Prize",
                1,
                Timestamp::now() + SignedDuration::from_hours(1),
            )
            .await
            .unwrap();
        assert!(
            store
                .join_giveaway(expired_ga.id, "user_gamma")
                .await
                .unwrap()
        );

        if let Storage::Memory(ref mem) = store {
            let mut g = mem.giveaways.get_mut(&expired_ga.id).unwrap();
            g.expires_at = Timestamp::now() - SignedDuration::from_mins(5);
        }

        let finished_expired = store
            .finish_expired_giveaways()
            .await
            .expect("finish expired giveaways");
        assert_eq!(finished_expired.len(), 1);
        assert_eq!(finished_expired[0].0.id, expired_ga.id);
        assert_eq!(finished_expired[0].1, vec!["user_gamma".to_string()]);

        let expired_after = store.get_giveaway(expired_ga.id).await.unwrap().unwrap();
        assert!(expired_after.ended);

        // Next poll should yield no expired giveaways
        let second_expired_poll = store
            .finish_expired_giveaways()
            .await
            .expect("second expired poll");
        assert!(second_expired_poll.is_empty());
    }

    #[tokio::test]
    async fn test_purchase_store_item_idempotency_memory_store() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_id = "guild_idem_test";
        let user_id = "user_idem_test";
        let user_2 = "user_idem_other";

        store
            .adjust_member_progress(guild_id, user_id, 0, 500, 0)
            .await
            .unwrap();
        store
            .adjust_member_progress(guild_id, user_2, 0, 500, 0)
            .await
            .unwrap();

        let item1 = store
            .create_store_item(guild_id, "Potion", "Heals 50 HP", 100, None, Some(3))
            .await
            .unwrap();

        let item2 = store
            .create_store_item(guild_id, "Elixir", "Restores Mana", 150, None, Some(2))
            .await
            .unwrap();

        // 1. First purchase with interaction_id "int_req_1"
        let (purchased, purchase, balance) = store
            .purchase_store_item(guild_id, user_id, item1.id, Some("int_req_1"))
            .await
            .unwrap();
        assert_eq!(balance, 400);
        assert_eq!(purchased.id, item1.id);
        assert_eq!(purchase.price_paid, 100);

        let items_after1 = store.list_store_items(guild_id).await.unwrap();
        let i1 = items_after1.iter().find(|i| i.id == item1.id).unwrap();
        assert_eq!(i1.stock, Some(2));

        // 2. Retry with exact same (guild_id, interaction_id, user_id, item_id)
        let (purchased_retry, purchase_retry, balance_retry) = store
            .purchase_store_item(guild_id, user_id, item1.id, Some("int_req_1"))
            .await
            .unwrap();
        assert_eq!(purchased_retry.id, item1.id);
        assert_eq!(purchase_retry.id, purchase.id);
        assert_eq!(balance_retry, 400, "balance must not debit again on retry");

        // Verify balance in storage still 400 and stock still 2
        let p_after_retry = store.get_member_progress(guild_id, user_id).await.unwrap();
        assert_eq!(p_after_retry.coins, 400);
        let items_after_retry = store.list_store_items(guild_id).await.unwrap();
        let i1_retry = items_after_retry.iter().find(|i| i.id == item1.id).unwrap();
        assert_eq!(i1_retry.stock, Some(2));

        // 3. Conflict: same interaction_id but different item
        let conflict_item = store
            .purchase_store_item(guild_id, user_id, item2.id, Some("int_req_1"))
            .await;
        assert!(
            conflict_item.is_err(),
            "same key with different item must fail"
        );
        assert!(
            conflict_item
                .unwrap_err()
                .to_string()
                .contains("idempotency conflict")
        );

        // 4. Conflict: same interaction_id but different user
        let conflict_user = store
            .purchase_store_item(guild_id, user_2, item1.id, Some("int_req_1"))
            .await;
        assert!(
            conflict_user.is_err(),
            "same key with different user must fail"
        );
        assert!(
            conflict_user
                .unwrap_err()
                .to_string()
                .contains("idempotency conflict")
        );

        // 5. Different interaction_id succeeds
        let (purchased2, purchase2, balance2) = store
            .purchase_store_item(guild_id, user_id, item2.id, Some("int_req_2"))
            .await
            .unwrap();
        assert_eq!(purchased2.id, item2.id);
        assert_eq!(balance2, 250);
        assert_ne!(purchase2.id, purchase.id);

        // 6. Erasure GDPR cleans up purchase requests
        let erasure = store
            .erase_guild_user_data(guild_id, user_id)
            .await
            .unwrap();
        assert!(erasure.related_records_erased > 0);
    }

    #[tokio::test]
    async fn test_memory_store_economy_idempotency_erasure_and_user_binding() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_id = "guild_erase_idem_test";
        let user_a = "user_a_idem";
        let user_b = "user_b_idem";

        // 1. User A claims work and crime
        let work_a = store
            .claim_work_reward(
                guild_id,
                user_a,
                Some("int_work_a"),
                100,
                100,
                60,
                Some(0.5),
            )
            .await
            .unwrap();
        assert!(matches!(work_a, WorkClaimOutcome::Claimed { .. }));

        let crime_a = store
            .claim_crime_reward(
                guild_id,
                user_a,
                Some("int_crime_a"),
                200,
                200,
                1.0,
                1.0,
                60,
                Some(0.1),
            )
            .await
            .unwrap();
        assert!(matches!(crime_a, CrimeClaimOutcome::Success { .. }));

        // 2. User B claims work
        let work_b = store
            .claim_work_reward(
                guild_id,
                user_b,
                Some("int_work_b"),
                100,
                100,
                60,
                Some(0.5),
            )
            .await
            .unwrap();
        assert!(matches!(work_b, WorkClaimOutcome::Claimed { .. }));

        // 3. Replay with same interaction_id by User A returns AlreadyProcessed
        let replay_a = store
            .claim_work_reward(
                guild_id,
                user_a,
                Some("int_work_a"),
                100,
                100,
                60,
                Some(0.5),
            )
            .await
            .unwrap();
        assert!(matches!(
            replay_a,
            WorkClaimOutcome::AlreadyProcessed { .. }
        ));

        // 4. Replay with User A's interaction_id by User B does NOT return User A's claim
        let cross_replay = store
            .claim_work_reward(
                guild_id,
                user_b,
                Some("int_work_a"),
                100,
                100,
                60,
                Some(0.5),
            )
            .await
            .unwrap();
        // Since int_work_a belongs to User A, User B hits cooldown (or new claim, not AlreadyProcessed)
        assert!(!matches!(
            cross_replay,
            WorkClaimOutcome::AlreadyProcessed { .. }
        ));

        // 5. Erase User A
        let erasure_a = store.erase_guild_user_data(guild_id, user_a).await.unwrap();
        assert!(
            erasure_a.related_records_erased >= 2,
            "must erase economy_idempotency entries for User A"
        );

        if let Storage::Memory(ref mem) = store {
            assert!(
                !mem.economy_idempotency
                    .contains_key(&(guild_id.to_string(), "int_work_a".to_string())),
                "User A's work idempotency entry must be deleted"
            );
            assert!(
                !mem.economy_idempotency
                    .contains_key(&(guild_id.to_string(), "int_crime_a".to_string())),
                "User A's crime idempotency entry must be deleted"
            );
            assert!(
                mem.economy_idempotency
                    .contains_key(&(guild_id.to_string(), "int_work_b".to_string())),
                "User B's idempotency entry must be preserved"
            );
        }
    }

    #[tokio::test]
    async fn test_memory_store_economy_retention_pruning() {
        let store = Storage::memory();
        let guild_id = "111000111000111000";
        let user_id = "222000222000222000";

        // Give user some coins
        store
            .adjust_member_progress(guild_id, user_id, 0, 1000, 0)
            .await
            .unwrap();

        // Create a store item
        let item = store
            .create_store_item(guild_id, "Hat", "A fancy hat", 100, None, Some(10))
            .await
            .unwrap();

        // Make an idempotent purchase
        let (purchased, p1, remaining_coins) = store
            .purchase_store_item(guild_id, user_id, item.id, Some("mem_purchase_idem_1"))
            .await
            .unwrap();
        assert_eq!(purchased.id, item.id);
        assert_eq!(remaining_coins, 900);

        // Claim work with interaction ID
        let work_res = store
            .claim_work_reward(
                guild_id,
                user_id,
                Some("mem_work_idem_1"),
                50,
                50,
                60,
                Some(0.5),
            )
            .await
            .unwrap();
        assert!(matches!(work_res, WorkClaimOutcome::Claimed { .. }));

        // Pruning with past cutoff does not remove active entries
        let past_cutoff = Timestamp::now() - SignedDuration::from_hours(1);
        let pruned_purchases_past = store
            .prune_economy_purchase_requests(past_cutoff, 100)
            .await
            .unwrap();
        assert_eq!(pruned_purchases_past, 0);

        let pruned_idem_past = store
            .prune_economy_idempotency(past_cutoff, 100)
            .await
            .unwrap();
        assert_eq!(pruned_idem_past, 0);

        // Verify purchase idempotency still works
        let (_, p_cached, coins_cached) = store
            .purchase_store_item(guild_id, user_id, item.id, Some("mem_purchase_idem_1"))
            .await
            .unwrap();
        assert_eq!(p_cached.id, p1.id);
        assert_eq!(coins_cached, 900); // snapshot balance_after at purchase time

        // Pruning with future cutoff removes auxiliary records
        let future_cutoff = Timestamp::now() + SignedDuration::from_hours(25);
        let pruned_purchases_future = store
            .prune_economy_purchase_requests(future_cutoff, 100)
            .await
            .unwrap();
        assert_eq!(pruned_purchases_future, 1);

        let pruned_idem_future = store
            .prune_economy_idempotency(future_cutoff, 100)
            .await
            .unwrap();
        assert_eq!(pruned_idem_future, 1);

        // Core business records (purchases, balance, stock) remain completely intact
        let purchases = store
            .list_store_purchases(guild_id, Some(user_id))
            .await
            .unwrap();
        assert_eq!(purchases.len(), 1);
        assert_eq!(purchases[0].id, p1.id);

        let progress = store.get_member_progress(guild_id, user_id).await.unwrap();
        assert_eq!(progress.coins, 950);

        let items = store.list_store_items(guild_id).await.unwrap();
        assert_eq!(items[0].stock, Some(9));
    }

    #[tokio::test]
    async fn test_get_module_settings_batch_memory_store_issue_339() {
        let store = Storage::memory();
        let guild_id = "100000000000000001";

        store
            .set_module_settings(guild_id, "mod_a", true, serde_json::json!({"key": "val_a"}))
            .await
            .unwrap();
        store
            .set_module_settings(
                guild_id,
                "mod_b",
                false,
                serde_json::json!({"key": "val_b"}),
            )
            .await
            .unwrap();

        let req_mods = vec!["mod_a".to_owned(), "mod_b".to_owned(), "mod_c".to_owned()];
        let batch = store
            .get_module_settings_batch(guild_id, &req_mods)
            .await
            .unwrap();

        assert_eq!(batch.len(), 2);
        assert!(batch.get("mod_a").unwrap().enabled);
        assert!(!batch.get("mod_b").unwrap().enabled);
        assert!(!batch.contains_key("mod_c"));

        // Empty request returns empty map without error
        let empty_batch = store
            .get_module_settings_batch(guild_id, &[])
            .await
            .unwrap();
        assert!(empty_batch.is_empty());
    }

    #[tokio::test]
    async fn test_approve_social_draft_two_person_policy_issue_338() {
        let store = Storage::memory();
        let guild_id = "100000000000000001";
        let author_id = "operator_author";
        let approver_id = "operator_approver";

        let draft = SocialPublicationDraft {
            id: Uuid::new_v4(),
            guild_id: guild_id.to_string(),
            author_id: author_id.to_string(),
            content: "Policy announcement".to_string(),
            media_urls: serde_json::json!([]),
            targets: serde_json::json!(["discord"]),
            scheduled_at: None,
            approved_by: None,
            status: "draft".to_string(),
            created_at: Timestamp::now(),
        };

        let created = store.create_social_draft(draft).await.unwrap();
        assert_eq!(created.status, "draft");
        assert_eq!(created.approved_by, None);

        // 1. Author self-approval must be rejected
        let self_res = store
            .approve_social_draft(guild_id, created.id, author_id)
            .await
            .unwrap();
        assert_eq!(self_res, Err(SocialDraftApprovalError::SelfApproval));

        // 2. Cross-guild approval must return NotFound
        let cross_guild_res = store
            .approve_social_draft("999999999999999999", created.id, approver_id)
            .await
            .unwrap();
        assert_eq!(cross_guild_res, Err(SocialDraftApprovalError::NotFound));

        // 3. Non-existent draft ID must return NotFound
        let not_found_res = store
            .approve_social_draft(guild_id, Uuid::new_v4(), approver_id)
            .await
            .unwrap();
        assert_eq!(not_found_res, Err(SocialDraftApprovalError::NotFound));

        // 4. Distinct approver must succeed
        let approved_res = store
            .approve_social_draft(guild_id, created.id, approver_id)
            .await
            .unwrap()
            .expect("approval should succeed");
        assert_eq!(approved_res.status, "approved");
        assert_eq!(approved_res.approved_by, Some(approver_id.to_string()));

        // 5. Subsequent approval attempt must return AlreadyDecided
        let reapprove_res = store
            .approve_social_draft(guild_id, created.id, "operator_other")
            .await
            .unwrap();
        assert_eq!(reapprove_res, Err(SocialDraftApprovalError::AlreadyDecided));

        // 6. Verify audit log integrity
        let events = store.list_audit_events(guild_id, 10).await.unwrap();
        assert_eq!(
            events.len(),
            2,
            "must have draft_created and draft_approved"
        );
        assert!(events.iter().any(|e| {
            e.module_id == "social_publisher"
                && e.event == "draft_created"
                && e.actor_id.as_deref() == Some(author_id)
                && e.data["draft_id"] == serde_json::json!(created.id)
                && e.data["author_id"] == serde_json::json!(author_id)
        }));
        assert!(events.iter().any(|e| {
            e.module_id == "social_publisher"
                && e.event == "draft_approved"
                && e.actor_id.as_deref() == Some(approver_id)
                && e.data["draft_id"] == serde_json::json!(created.id)
                && e.data["author_id"] == serde_json::json!(author_id)
                && e.data["approver_id"] == serde_json::json!(approver_id)
        }));
    }

    #[tokio::test]
    async fn test_social_draft_audit_failure_atomic_rollback_issue_341() {
        let store = Storage::memory();
        let guild_id = "100000000000000002";
        let author_id = "author_rollback_test";
        let approver_id = "approver_rollback_test";

        let draft_1 = SocialPublicationDraft {
            id: Uuid::new_v4(),
            guild_id: guild_id.to_string(),
            author_id: author_id.to_string(),
            content: "Draft to rollback on create".to_string(),
            media_urls: serde_json::json!([]),
            targets: serde_json::json!(["discord"]),
            scheduled_at: None,
            approved_by: None,
            status: "draft".to_string(),
            created_at: Timestamp::now(),
        };

        // 1. Injected audit failure on create must rollback
        store.inject_audit_failure(true);
        let create_err = store.create_social_draft(draft_1).await;
        assert!(create_err.is_err(), "create must fail when audit fails");
        let drafts_after_fail = store.list_social_drafts(guild_id).await.unwrap();
        assert!(
            drafts_after_fail.is_empty(),
            "draft must be rolled back on audit failure"
        );
        assert_eq!(
            store.list_audit_events(guild_id, 10).await.unwrap().len(),
            0
        );

        // 2. Normal create succeeds and writes audit
        store.inject_audit_failure(false);
        let draft_2 = SocialPublicationDraft {
            id: Uuid::new_v4(),
            guild_id: guild_id.to_string(),
            author_id: author_id.to_string(),
            content: "Valid draft".to_string(),
            media_urls: serde_json::json!([]),
            targets: serde_json::json!(["discord"]),
            scheduled_at: None,
            approved_by: None,
            status: "draft".to_string(),
            created_at: Timestamp::now(),
        };
        let created = store.create_social_draft(draft_2).await.unwrap();
        assert_eq!(created.status, "draft");
        assert_eq!(
            store.list_audit_events(guild_id, 10).await.unwrap().len(),
            1
        );

        // 3. Injected audit failure on approve must rollback draft status
        store.inject_audit_failure(true);
        let approve_err = store
            .approve_social_draft(guild_id, created.id, approver_id)
            .await;
        assert!(approve_err.is_err(), "approve must fail when audit fails");

        let drafts_after_approve_fail = store.list_social_drafts(guild_id).await.unwrap();
        assert_eq!(drafts_after_approve_fail.len(), 1);
        assert_eq!(
            drafts_after_approve_fail[0].status, "draft",
            "draft status must rollback to 'draft'"
        );
        assert_eq!(
            drafts_after_approve_fail[0].approved_by, None,
            "draft approved_by must rollback to None"
        );
        // Still only 1 audit event (draft_created)
        assert_eq!(
            store.list_audit_events(guild_id, 10).await.unwrap().len(),
            1
        );

        // 4. Normal approve succeeds and writes second audit
        store.inject_audit_failure(false);
        let approved = store
            .approve_social_draft(guild_id, created.id, approver_id)
            .await
            .unwrap()
            .expect("approval should succeed");
        assert_eq!(approved.status, "approved");
        assert_eq!(approved.approved_by, Some(approver_id.to_string()));

        let final_events = store.list_audit_events(guild_id, 10).await.unwrap();
        assert_eq!(
            final_events.len(),
            2,
            "must have draft_created and draft_approved"
        );
    }

    #[tokio::test]
    async fn test_reject_social_draft_lifecycle_and_audit_issue_392() {
        let store = Storage::memory();
        let guild_id = "100000000000000002";
        let author_id = "operator_author";
        let other_id = "operator_moderator";

        let draft = SocialPublicationDraft {
            id: Uuid::new_v4(),
            guild_id: guild_id.to_string(),
            author_id: author_id.to_string(),
            content: "Draft to be rejected".to_string(),
            media_urls: serde_json::json!([]),
            targets: serde_json::json!(["discord"]),
            scheduled_at: None,
            approved_by: None,
            status: "draft".to_string(),
            created_at: Timestamp::now(),
        };

        let created = store.create_social_draft(draft).await.unwrap();
        assert_eq!(created.status, "draft");

        // 1. Cross-guild rejection must return NotFound
        let cross_guild_res = store
            .reject_social_draft("999999999999999999", created.id, author_id, None)
            .await
            .unwrap();
        assert_eq!(cross_guild_res, Err(SocialDraftApprovalError::NotFound));

        // 2. Non-existent draft ID rejection must return NotFound
        let not_found_res = store
            .reject_social_draft(guild_id, Uuid::new_v4(), author_id, None)
            .await
            .unwrap();
        assert_eq!(not_found_res, Err(SocialDraftApprovalError::NotFound));

        // 3. Author self-reject MUST succeed (single-admin / self-cancel workflow)
        let reject_res = store
            .reject_social_draft(guild_id, created.id, author_id, Some("Obsolete content"))
            .await
            .unwrap()
            .expect("rejection by author should succeed");
        assert_eq!(reject_res.status, "rejected");

        // 4. Subsequent rejection or approval attempt must return AlreadyDecided
        let re_reject_res = store
            .reject_social_draft(guild_id, created.id, other_id, None)
            .await
            .unwrap();
        assert_eq!(re_reject_res, Err(SocialDraftApprovalError::AlreadyDecided));

        let approve_rejected_res = store
            .approve_social_draft(guild_id, created.id, other_id)
            .await
            .unwrap();
        assert_eq!(
            approve_rejected_res,
            Err(SocialDraftApprovalError::AlreadyDecided)
        );

        // 5. Verify audit log entry
        let events = store.list_audit_events(guild_id, 10).await.unwrap();
        assert_eq!(
            events.len(),
            2,
            "must have draft_created and draft_rejected"
        );
        assert!(events.iter().any(|e| {
            e.module_id == "social_publisher"
                && e.event == "draft_rejected"
                && e.actor_id.as_deref() == Some(author_id)
                && e.data["draft_id"] == serde_json::json!(created.id)
                && e.data["author_id"] == serde_json::json!(author_id)
                && e.data["actor_id"] == serde_json::json!(author_id)
                && e.data["reason"] == "Obsolete content"
        }));

        // 6. Test audit failure rollback
        let draft2 = SocialPublicationDraft {
            id: Uuid::new_v4(),
            guild_id: guild_id.to_string(),
            author_id: author_id.to_string(),
            content: "Draft rollback test".to_string(),
            media_urls: serde_json::json!([]),
            targets: serde_json::json!(["twitter"]),
            scheduled_at: None,
            approved_by: None,
            status: "draft".to_string(),
            created_at: Timestamp::now(),
        };
        let created2 = store.create_social_draft(draft2).await.unwrap();

        store.inject_audit_failure(true);
        let reject_err = store
            .reject_social_draft(guild_id, created2.id, author_id, Some("fail test"))
            .await;
        assert!(reject_err.is_err(), "reject must fail when audit fails");

        let drafts_after_fail = store.list_social_drafts(guild_id).await.unwrap();
        let target_draft = drafts_after_fail
            .iter()
            .find(|d| d.id == created2.id)
            .unwrap();
        assert_eq!(
            target_draft.status, "draft",
            "draft status must rollback to 'draft'"
        );

        store.inject_audit_failure(false);
        let ok_reject = store
            .reject_social_draft(guild_id, created2.id, author_id, None)
            .await
            .unwrap()
            .expect("rejection should succeed when audit recovers");
        assert_eq!(ok_reject.status, "rejected");
    }

    #[tokio::test]
    async fn test_scheduled_events_content_validation_quota_and_pagination_issue_393() {
        // 1. Content validation unit tests
        // 1a. Empty or whitespace-only title
        assert!(validate_scheduled_event_content("", "valid description").is_err());
        assert!(validate_scheduled_event_content("   ", "valid description").is_err());

        // 1b. Title exceeding 200 chars
        let long_title = "a".repeat(201);
        assert!(validate_scheduled_event_content(&long_title, "valid description").is_err());

        // 1c. Description exceeding 4000 chars
        let long_desc = "d".repeat(4001);
        assert!(validate_scheduled_event_content("Valid Title", &long_desc).is_err());

        // 1d. Valid content is trimmed and returned
        let (t, d) =
            validate_scheduled_event_content("  My Event  ", "  Detailed Description  ").unwrap();
        assert_eq!(t, "My Event");
        assert_eq!(d, "Detailed Description");

        // 2. Keyset cursor encode / decode & tamper tests
        let guild_id = "393000000000000001";
        let other_guild_id = "393000000000000002";
        let now = Timestamp::now();
        let ev_id = Uuid::new_v4();

        let cursor_str = encode_scheduled_event_cursor(guild_id, &now, &ev_id);
        let decoded = decode_scheduled_event_cursor(&cursor_str).unwrap();
        assert_eq!(decoded.guild_id, guild_id);
        assert_eq!(decoded.id, ev_id);
        assert_eq!(decoded.start_time.as_second(), now.as_second());

        // Invalid cursor formats
        assert!(decode_scheduled_event_cursor("").is_err());
        assert!(decode_scheduled_event_cursor("invalid-base64!").is_err());
        assert!(decode_scheduled_event_cursor("v2|guild|time|id").is_err());

        // 3. Storage lifecycle: Quota enforcement and slot reclamation via delete
        let store = Storage::memory();
        store.set_scheduled_events_quota_for_test(Some(2));

        let ev1 = store
            .create_scheduled_event(
                guild_id,
                "  Event 1  ",
                "  Description 1  ",
                now + SignedDuration::from_hours(1),
                Some(now + SignedDuration::from_hours(2)),
                "UTC",
                Some(10),
            )
            .await
            .unwrap();
        assert_eq!(ev1.title, "Event 1");
        assert_eq!(ev1.description, "Description 1");

        let ev2 = store
            .create_scheduled_event(
                guild_id,
                "Event 2",
                "Description 2",
                now + SignedDuration::from_hours(3),
                None,
                "UTC",
                None,
            )
            .await
            .unwrap();

        // 3rd event exceeds quota
        let quota_err = store
            .create_scheduled_event(
                guild_id,
                "Event 3",
                "Description 3",
                now + SignedDuration::from_hours(5),
                None,
                "UTC",
                None,
            )
            .await;
        assert!(quota_err.is_err(), "must fail when quota is exceeded");
        let err_msg = quota_err.err().unwrap().to_string();
        assert!(err_msg.contains("quota exceeded"));

        // Delete non-existent event -> false
        assert!(
            !store
                .delete_scheduled_event(guild_id, Uuid::new_v4())
                .await
                .unwrap()
        );
        // Delete cross-guild event -> false
        assert!(
            !store
                .delete_scheduled_event(other_guild_id, ev1.id)
                .await
                .unwrap()
        );

        // Delete ev1 -> slot reclaimed
        assert!(
            store
                .delete_scheduled_event(guild_id, ev1.id)
                .await
                .unwrap()
        );
        // Second delete -> false
        assert!(
            !store
                .delete_scheduled_event(guild_id, ev1.id)
                .await
                .unwrap()
        );

        // Now event 3 can be created because slot was reclaimed
        let ev3 = store
            .create_scheduled_event(
                guild_id,
                "Event 3",
                "Description 3",
                now + SignedDuration::from_hours(5),
                None,
                "UTC",
                None,
            )
            .await
            .unwrap();
        assert_eq!(ev3.title, "Event 3");

        // 4. Keyset pagination with tiebreakers and bounded top-K
        store.set_scheduled_events_quota_for_test(None);
        let shared_time = now + SignedDuration::from_hours(10);
        let ev4 = store
            .create_scheduled_event(
                guild_id,
                "Event 4",
                "Same time",
                shared_time,
                None,
                "UTC",
                None,
            )
            .await
            .unwrap();
        let ev5 = store
            .create_scheduled_event(
                guild_id,
                "Event 5",
                "Same time tiebreaker",
                shared_time,
                None,
                "UTC",
                None,
            )
            .await
            .unwrap();

        // Create an event in other_guild_id to ensure tenant isolation
        store
            .create_scheduled_event(
                other_guild_id,
                "Foreign Event",
                "Foreign",
                now + SignedDuration::from_hours(1),
                None,
                "UTC",
                None,
            )
            .await
            .unwrap();

        // Page 1 with limit 2
        let p1 = store
            .list_scheduled_events_page(guild_id, 2, None)
            .await
            .unwrap();
        assert_eq!(p1.items.len(), 2);
        assert!(p1.has_more);
        assert!(p1.next_cursor.is_some());
        assert_eq!(p1.items[0].id, ev2.id);
        assert_eq!(p1.items[1].id, ev3.id);

        // Page 2
        let c1 = decode_scheduled_event_cursor(p1.next_cursor.as_deref().unwrap()).unwrap();
        let p2 = store
            .list_scheduled_events_page(guild_id, 2, Some((&c1.start_time, &c1.id)))
            .await
            .unwrap();
        assert_eq!(p2.items.len(), 2);
        assert!(!p2.has_more);
        assert!(p2.next_cursor.is_none());
        // Verify deterministic tiebreaker order for identical start_time:
        let expected_first_tie = if ev4.id < ev5.id { ev4.id } else { ev5.id };
        let expected_second_tie = if ev4.id < ev5.id { ev5.id } else { ev4.id };
        assert_eq!(p2.items[0].id, expected_first_tie);
        assert_eq!(p2.items[1].id, expected_second_tie);
    }

    #[tokio::test]
    async fn test_get_granted_role_rewards_batch_query_issue_365() {
        let store = Storage::memory();
        let guild_a = "990001";
        let guild_b = "990002";
        let user_1 = "1001";
        let user_2 = "1002";

        // Record several role rewards
        store
            .record_role_reward_granted(guild_a, user_1, "role_a", 1)
            .await
            .unwrap();
        store
            .record_role_reward_granted(guild_a, user_1, "role_b", 2)
            .await
            .unwrap();
        store
            .record_role_reward_granted(guild_a, user_2, "role_c", 1)
            .await
            .unwrap();
        store
            .record_role_reward_granted(guild_b, user_1, "role_d", 1)
            .await
            .unwrap();

        let user_1_guild_a = store
            .get_granted_role_rewards(guild_a, user_1)
            .await
            .unwrap();
        assert_eq!(user_1_guild_a.len(), 2);
        assert!(user_1_guild_a.contains("role_a"));
        assert!(user_1_guild_a.contains("role_b"));

        let user_2_guild_a = store
            .get_granted_role_rewards(guild_a, user_2)
            .await
            .unwrap();
        assert_eq!(user_2_guild_a.len(), 1);
        assert!(user_2_guild_a.contains("role_c"));

        let user_1_guild_b = store
            .get_granted_role_rewards(guild_b, user_1)
            .await
            .unwrap();
        assert_eq!(user_1_guild_b.len(), 1);
        assert!(user_1_guild_b.contains("role_d"));

        let non_existent = store
            .get_granted_role_rewards(guild_a, "9999")
            .await
            .unwrap();
        assert!(non_existent.is_empty());
    }

    #[test]
    fn test_validate_poll_input_boundaries_and_rejections_issue_373() {
        use super::*;

        // Valid 2 options
        let ok_2 = vec!["A".to_string(), "B".to_string()];
        assert!(validate_poll_input("Valid Question?", &ok_2).is_ok());

        // Valid 10 options
        let ok_10: Vec<String> = (1..=10).map(|i| format!("Opt {i}")).collect();
        assert!(validate_poll_input("Valid Question?", &ok_10).is_ok());

        // Empty / whitespace question
        assert!(validate_poll_input("", &ok_2).is_err());
        assert!(validate_poll_input("   \t\n  ", &ok_2).is_err());

        // Question too long (> 300 chars)
        let long_q = "q".repeat(301);
        assert!(validate_poll_input(&long_q, &ok_2).is_err());
        let max_q = "q".repeat(300);
        assert!(validate_poll_input(&max_q, &ok_2).is_ok());

        // Options count boundaries (< 2 or > 10)
        assert!(validate_poll_input("Q", &[]).is_err());
        assert!(validate_poll_input("Q", &["Single".to_string()]).is_err());
        let too_many: Vec<String> = (1..=11).map(|i| format!("Opt {i}")).collect();
        assert!(validate_poll_input("Q", &too_many).is_err());

        // Option length boundaries
        let empty_opt = vec!["Valid".to_string(), "".to_string()];
        assert!(validate_poll_input("Q", &empty_opt).is_err());
        let ws_opt = vec!["Valid".to_string(), "   ".to_string()];
        assert!(validate_poll_input("Q", &ws_opt).is_err());
        let long_opt = vec!["Valid".to_string(), "o".repeat(56)];
        assert!(validate_poll_input("Q", &long_opt).is_err());
        let max_opt = vec!["Valid".to_string(), "o".repeat(55)];
        assert!(validate_poll_input("Q", &max_opt).is_ok());

        // Duplicate options (case-insensitive)
        let dup = vec!["Option 1".to_string(), "option 1".to_string()];
        assert!(validate_poll_input("Q", &dup).is_err());
    }

    #[test]
    fn test_store_purchase_cursor_encoding_and_validation_issue_387() {
        let guild_id = "guild_123";
        let user_id = "user_456";
        let now = Timestamp::now();
        let pid = Uuid::new_v4();

        // 1. Round-trip with user_id
        let encoded = encode_store_purchase_cursor(guild_id, Some(user_id), &now, &pid);
        let decoded = decode_store_purchase_cursor(&encoded).expect("decode valid cursor");
        assert_eq!(decoded.guild_id.as_deref(), Some(guild_id));
        assert_eq!(decoded.user_id.as_deref(), Some(user_id));
        assert_eq!(decoded.id, pid);
        assert_eq!(decoded.created_at.as_millisecond(), now.as_millisecond());

        // 2. Round-trip without user_id (admin cursor)
        let encoded_admin = encode_store_purchase_cursor(guild_id, None, &now, &pid);
        let decoded_admin =
            decode_store_purchase_cursor(&encoded_admin).expect("decode valid admin cursor");
        assert_eq!(decoded_admin.guild_id.as_deref(), Some(guild_id));
        assert!(decoded_admin.user_id.is_none());
        assert_eq!(decoded_admin.id, pid);

        // 3. Fallback: plain "timestamp|uuid"
        let plain_cursor = format!("{}|{}", now.to_rfc3339(), pid);
        let decoded_plain =
            decode_store_purchase_cursor(&plain_cursor).expect("decode plain cursor");
        assert!(decoded_plain.guild_id.is_none());
        assert!(decoded_plain.user_id.is_none());
        assert_eq!(decoded_plain.id, pid);

        // 4. Fallback: base64 encoded "timestamp:uuid"
        let colon_cursor = format!("{}:{}", now.to_rfc3339(), pid);
        let encoded_colon = base64url_encode_store_cursor(colon_cursor.as_bytes());
        let decoded_colon =
            decode_store_purchase_cursor(&encoded_colon).expect("decode colon cursor");
        assert_eq!(decoded_colon.id, pid);

        // 5. Error handling
        assert!(
            decode_store_purchase_cursor("").is_err(),
            "empty cursor must fail"
        );
        assert!(
            decode_store_purchase_cursor("   ").is_err(),
            "whitespace cursor must fail"
        );
        assert!(
            decode_store_purchase_cursor(&"a".repeat(513)).is_err(),
            "oversized cursor must fail"
        );
        assert!(decode_store_purchase_cursor("not_a_valid_cursor_string").is_err());
        assert!(decode_store_purchase_cursor("2026-99-99T99:99:99Z|invalid_uuid").is_err());
    }

    #[tokio::test]
    async fn test_memory_store_purchases_keyset_pagination_and_tie_breaking_issue_387() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_id = "test_guild_pagi";
        let user_id = "test_user_pagi";
        let other_user = "test_user_other";
        let other_guild = "other_guild";

        // Create store items
        let item = store
            .create_store_item(guild_id, "Test Item", "Desc", 10, None, None)
            .await
            .unwrap();

        // Populate 10 purchases: 5 pairs with equal timestamps to verify id DESC tie-breaker
        let base_time = Timestamp::now() - SignedDuration::from_hours(10);
        let mut ids = Vec::new();
        for i in 0..10 {
            let dt = base_time + SignedDuration::from_mins((i / 2) * 5);
            let purchase = StorePurchase {
                id: Uuid::new_v4(),
                guild_id: guild_id.to_string(),
                user_id: user_id.to_string(),
                item_id: item.id,
                price_paid: 10,
                role_id: None,
                fulfillment_status: "completed".to_string(),
                failure_reason: None,
                fulfilled_at: Some(dt),
                lease_expires_at: None,
                created_at: dt,
            };
            ids.push(purchase.id);
            store.insert_store_purchase_for_test(purchase);
        }

        // Add 1 purchase for other user and 1 for other guild
        store.insert_store_purchase_for_test(StorePurchase {
            id: Uuid::new_v4(),
            guild_id: guild_id.to_string(),
            user_id: other_user.to_string(),
            item_id: item.id,
            price_paid: 10,
            role_id: None,
            fulfillment_status: "completed".to_string(),
            failure_reason: None,
            fulfilled_at: Some(base_time),
            lease_expires_at: None,
            created_at: base_time,
        });
        store.insert_store_purchase_for_test(StorePurchase {
            id: Uuid::new_v4(),
            guild_id: other_guild.to_string(),
            user_id: user_id.to_string(),
            item_id: item.id,
            price_paid: 10,
            role_id: None,
            fulfillment_status: "completed".to_string(),
            failure_reason: None,
            fulfilled_at: Some(base_time),
            lease_expires_at: None,
            created_at: base_time,
        });

        // Page 1: limit 4
        let p1 = store
            .list_store_purchases_page(guild_id, Some(user_id), 4, None)
            .await
            .unwrap();
        assert_eq!(p1.purchases.len(), 4);
        assert!(p1.has_more);
        assert!(p1.next_cursor.is_some());

        // Page 2: limit 4 with cursor from page 1
        let cur1 = decode_store_purchase_cursor(p1.next_cursor.as_deref().unwrap()).unwrap();
        let p2 = store
            .list_store_purchases_page(
                guild_id,
                Some(user_id),
                4,
                Some((&cur1.created_at, &cur1.id)),
            )
            .await
            .unwrap();
        assert_eq!(p2.purchases.len(), 4);
        assert!(p2.has_more);
        assert!(p2.next_cursor.is_some());

        // Page 3: limit 4 with cursor from page 2 (remaining 2 items)
        let cur2 = decode_store_purchase_cursor(p2.next_cursor.as_deref().unwrap()).unwrap();
        let p3 = store
            .list_store_purchases_page(
                guild_id,
                Some(user_id),
                4,
                Some((&cur2.created_at, &cur2.id)),
            )
            .await
            .unwrap();
        assert_eq!(p3.purchases.len(), 2);
        assert!(!p3.has_more);
        assert!(p3.next_cursor.is_none());

        // Verify all 10 unique IDs were retrieved across the 3 pages
        let all_paged_ids: Vec<Uuid> = p1
            .purchases
            .into_iter()
            .chain(p2.purchases.into_iter())
            .chain(p3.purchases.into_iter())
            .map(|p| p.id)
            .collect();
        assert_eq!(all_paged_ids.len(), 10);
        let unique_count: std::collections::HashSet<Uuid> = all_paged_ids.iter().copied().collect();
        assert_eq!(
            unique_count.len(),
            10,
            "Every item must be returned exactly once"
        );

        // Verify strictly descending order (created_at DESC, id DESC)
        let full_list = store
            .list_store_purchases(guild_id, Some(user_id))
            .await
            .unwrap();
        let expected_ordered_ids: Vec<Uuid> = full_list.into_iter().map(|p| p.id).collect();
        assert_eq!(all_paged_ids, expected_ordered_ids);
    }

    #[test]
    fn test_store_item_cursor_encoding_and_validation_issue_389() {
        let guild_id = "guild_test_123";
        let now = Timestamp::now();
        let item_id = Uuid::new_v4();

        // 1. Round-trip valid cursor
        let encoded = encode_store_item_cursor(guild_id, &now, &item_id);
        let decoded = decode_store_item_cursor(&encoded).expect("decode valid item cursor");
        assert_eq!(decoded.guild_id, guild_id);
        assert_eq!(decoded.id, item_id);
        assert_eq!(decoded.created_at.as_millisecond(), now.as_millisecond());

        // 2. Error handling: empty and malformed cursors
        assert!(decode_store_item_cursor("").is_err());
        assert!(decode_store_item_cursor("   ").is_err());
        assert!(decode_store_item_cursor("invalid_base64!@#$").is_err());
        let bad_version = base64url_encode_store_cursor(
            b"v2|guild|2026-01-01T00:00:00Z|00000000-0000-0000-0000-000000000000",
        );
        assert!(decode_store_item_cursor(&bad_version).is_err());
        let empty_guild = base64url_encode_store_cursor(
            b"v1||2026-01-01T00:00:00Z|00000000-0000-0000-0000-000000000000",
        );
        assert!(decode_store_item_cursor(&empty_guild).is_err());
    }

    #[tokio::test]
    async fn test_memory_store_items_keyset_pagination_and_tie_breaking_issue_389() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_id = "guild_items_pagi";
        let other_guild = "guild_other";

        // Create 10 items with pairwise equal timestamps to test (created_at DESC, id DESC)
        let base_time = Timestamp::now() - SignedDuration::from_hours(5);
        let mut expected_ids = Vec::new();
        for i in 0..10 {
            let dt = base_time + SignedDuration::from_mins((i / 2) * 10);
            let item = StoreItem {
                id: Uuid::new_v4(),
                guild_id: guild_id.to_string(),
                name: format!("Item {i}"),
                description: format!("Desc {i}"),
                price: 100 + i,
                role_id: None,
                stock: Some(10),
                created_at: dt,
            };
            expected_ids.push(item.id);
            store.insert_store_item_for_test(item);
        }

        // Add 1 item for a different guild to test isolation
        store.insert_store_item_for_test(StoreItem {
            id: Uuid::new_v4(),
            guild_id: other_guild.to_string(),
            name: "Other Guild Item".to_string(),
            description: "Desc".to_string(),
            price: 50,
            role_id: None,
            stock: None,
            created_at: base_time,
        });

        // Page 1: limit 4
        let p1 = store
            .list_store_items_page(guild_id, 4, None)
            .await
            .unwrap();
        assert_eq!(p1.items.len(), 4);
        assert!(p1.has_more);
        assert!(p1.next_cursor.is_some());

        // Page 2: limit 4 with cursor
        let p2 = store
            .list_store_items_page(guild_id, 4, p1.next_cursor.as_deref())
            .await
            .unwrap();
        assert_eq!(p2.items.len(), 4);
        assert!(p2.has_more);
        assert!(p2.next_cursor.is_some());

        // Page 3: limit 4 (remaining 2)
        let p3 = store
            .list_store_items_page(guild_id, 4, p2.next_cursor.as_deref())
            .await
            .unwrap();
        assert_eq!(p3.items.len(), 2);
        assert!(!p3.has_more);
        assert!(p3.next_cursor.is_none());

        // Verify all 10 unique items were returned
        let all_ids: Vec<Uuid> = p1
            .items
            .into_iter()
            .chain(p2.items.into_iter())
            .chain(p3.items.into_iter())
            .map(|i| i.id)
            .collect();
        assert_eq!(all_ids.len(), 10);
        let unique_set: std::collections::HashSet<Uuid> = all_ids.iter().copied().collect();
        assert_eq!(unique_set.len(), 10);

        // Verify cross-guild cursor rejected
        let foreign_cursor = encode_store_item_cursor(other_guild, &base_time, &expected_ids[0]);
        let foreign_res = store
            .list_store_items_page(guild_id, 4, Some(&foreign_cursor))
            .await;
        assert!(foreign_res.is_err(), "cross-guild cursor must be rejected");
    }

    #[tokio::test]
    async fn test_store_items_quota_enforcement_and_validation_issue_389() {
        let mem = MemoryStore::default();
        let store = Storage::Memory(mem.clone());
        let guild_id = "quota_guild_1";

        // Input validation checks
        assert!(
            store
                .create_store_item(guild_id, "", "Desc", 100, None, None)
                .await
                .is_err()
        );
        assert!(
            store
                .create_store_item(guild_id, "   ", "Desc", 100, None, None)
                .await
                .is_err()
        );
        assert!(
            store
                .create_store_item(guild_id, &"a".repeat(101), "Desc", 100, None, None)
                .await
                .is_err()
        );
        assert!(
            store
                .create_store_item(guild_id, "Valid", &"d".repeat(1001), 100, None, None)
                .await
                .is_err()
        );
        assert!(
            store
                .create_store_item(guild_id, "Valid", "Desc", -1, None, None)
                .await
                .is_err()
        );
        assert!(
            store
                .create_store_item(guild_id, "Valid", "Desc", 10, None, Some(-1))
                .await
                .is_err()
        );

        // Quota check with test override
        mem.set_store_items_quota_for_test(Some(2));

        // Item 1 succeeds
        assert!(
            store
                .create_store_item(guild_id, "Item 1", "Desc", 10, None, None)
                .await
                .is_ok()
        );
        // Item 2 succeeds
        assert!(
            store
                .create_store_item(guild_id, "Item 2", "Desc", 20, None, None)
                .await
                .is_ok()
        );
        // Item 3 exceeds quota of 2
        let err3 = store
            .create_store_item(guild_id, "Item 3", "Desc", 30, None, None)
            .await
            .unwrap_err();
        assert!(err3.to_string().contains("quota exceeded"));

        // Different guild has separate quota
        assert!(
            store
                .create_store_item("other_guild", "Item A", "Desc", 10, None, None)
                .await
                .is_ok()
        );
    }

    #[tokio::test]
    async fn test_store_item_batch_name_and_point_lookup_issue_389() {
        let store = Storage::Memory(MemoryStore::default());
        let guild_id = "lookup_guild";

        let item1 = store
            .create_store_item(guild_id, "Diamond Sword", "Sharp weapon", 500, None, None)
            .await
            .unwrap();
        let item2 = store
            .create_store_item(guild_id, "Iron Shield", "Protective gear", 300, None, None)
            .await
            .unwrap();

        // 1. Batch name lookup by IDs
        let names = store
            .list_store_item_names_by_ids(guild_id, &[item1.id, item2.id])
            .await
            .unwrap();
        assert_eq!(names.len(), 2);
        assert_eq!(
            names.get(&item1.id).map(String::as_str),
            Some("Diamond Sword")
        );
        assert_eq!(
            names.get(&item2.id).map(String::as_str),
            Some("Iron Shield")
        );

        // Non-existent ID is omitted
        let random_id = Uuid::new_v4();
        let names_with_missing = store
            .list_store_item_names_by_ids(guild_id, &[item1.id, random_id])
            .await
            .unwrap();
        assert_eq!(names_with_missing.len(), 1);

        // Foreign guild query returns empty
        let foreign_names = store
            .list_store_item_names_by_ids("foreign_guild", &[item1.id])
            .await
            .unwrap();
        assert!(foreign_names.is_empty());

        // 2. Point lookup find_store_item
        // By UUID
        let found_uuid = store
            .find_store_item(guild_id, &item1.id.to_string())
            .await
            .unwrap();
        assert_eq!(found_uuid.map(|i| i.id), Some(item1.id));

        // By Exact name
        let found_name = store
            .find_store_item(guild_id, "Diamond Sword")
            .await
            .unwrap();
        assert_eq!(found_name.map(|i| i.id), Some(item1.id));

        // By Case-insensitive name
        let found_ci = store
            .find_store_item(guild_id, "diamond sword")
            .await
            .unwrap();
        assert_eq!(found_ci.map(|i| i.id), Some(item1.id));

        // By Normalized slug
        let found_slug = store
            .find_store_item(guild_id, "iron-shield")
            .await
            .unwrap();
        assert_eq!(found_slug.map(|i| i.id), Some(item2.id));

        // Non-existent returns None
        let not_found = store
            .find_store_item(guild_id, "Golden Apple")
            .await
            .unwrap();
        assert!(not_found.is_none());
    }

    #[test]
    fn test_social_draft_cursor_encoding_and_validation_issue_390() {
        let guild_id = "guild_12345";
        let now = Timestamp::now();
        let draft_id = Uuid::new_v4();

        // 1. With status
        let cursor_with_status =
            encode_social_draft_cursor(guild_id, Some("draft"), &now, &draft_id);
        let decoded = decode_social_draft_cursor(&cursor_with_status).unwrap();
        assert_eq!(decoded.guild_id, guild_id);
        assert_eq!(decoded.status.as_deref(), Some("draft"));
        assert_eq!(decoded.created_at.as_millisecond(), now.as_millisecond());
        assert_eq!(decoded.id, draft_id);

        // 2. Without status
        let cursor_no_status = encode_social_draft_cursor(guild_id, None, &now, &draft_id);
        let decoded_no_status = decode_social_draft_cursor(&cursor_no_status).unwrap();
        assert_eq!(decoded_no_status.guild_id, guild_id);
        assert!(decoded_no_status.status.is_none());
        assert_eq!(
            decoded_no_status.created_at.as_millisecond(),
            now.as_millisecond()
        );
        assert_eq!(decoded_no_status.id, draft_id);

        // 3. Error cases
        assert!(decode_social_draft_cursor("").is_err());
        assert!(decode_social_draft_cursor("   ").is_err());
        assert!(decode_social_draft_cursor("invalid_base64!@#$").is_err());
        let bad_ver = base64url_encode_store_cursor(
            b"v2|guild|draft|2026-01-01T00:00:00Z|00000000-0000-0000-0000-000000000000",
        );
        assert!(decode_social_draft_cursor(&bad_ver).is_err());
        let missing_guild = base64url_encode_store_cursor(
            b"v1||draft|2026-01-01T00:00:00Z|00000000-0000-0000-0000-000000000000",
        );
        assert!(decode_social_draft_cursor(&missing_guild).is_err());
        let bad_date = base64url_encode_store_cursor(
            b"v1|guild|draft|not_a_date|00000000-0000-0000-0000-000000000000",
        );
        assert!(decode_social_draft_cursor(&bad_date).is_err());
        let bad_uuid =
            base64url_encode_store_cursor(b"v1|guild|draft|2026-01-01T00:00:00Z|not_a_uuid");
        assert!(decode_social_draft_cursor(&bad_uuid).is_err());
    }

    #[tokio::test]
    async fn test_memory_social_drafts_keyset_pagination_and_tie_breaking_issue_390() {
        let mem = MemoryStore::default();
        let store = Storage::Memory(mem.clone());
        let guild_id = "social_guild_1";
        let other_guild = "social_guild_2";
        let base_time = Timestamp::now();

        // Insert 6 drafts with known ordering
        let mut expected_draft_ids = Vec::new();
        for i in 0..6 {
            // i=2 and i=3 share the exact same timestamp to test deterministic tie-breaking by UUID
            let dt = base_time + SignedDuration::from_mins((i / 2) * 5);
            let status = if i < 4 { "draft" } else { "approved" };
            let draft = SocialPublicationDraft {
                id: Uuid::new_v4(),
                guild_id: guild_id.to_string(),
                author_id: format!("author_{i}"),
                content: format!("Post {i}"),
                media_urls: serde_json::json!([]),
                targets: serde_json::json!(["discord"]),
                scheduled_at: None,
                approved_by: if status == "approved" {
                    Some("approver_1".to_string())
                } else {
                    None
                },
                status: status.to_string(),
                created_at: dt,
            };
            if status == "draft" {
                expected_draft_ids.push(draft.id);
            }
            store.create_social_draft(draft).await.unwrap();
        }

        // Insert foreign guild draft
        let foreign_draft = SocialPublicationDraft {
            id: Uuid::new_v4(),
            guild_id: other_guild.to_string(),
            author_id: "foreign_author".to_string(),
            content: "Foreign post".to_string(),
            media_urls: serde_json::json!([]),
            targets: serde_json::json!(["discord"]),
            scheduled_at: None,
            approved_by: None,
            status: "draft".to_string(),
            created_at: base_time,
        };
        store.create_social_draft(foreign_draft).await.unwrap();

        // Page 1: limit 2 for "draft" status
        let p1 = store
            .list_social_drafts_page(guild_id, Some("draft"), 2, None)
            .await
            .unwrap();
        assert_eq!(p1.items.len(), 2);
        assert!(p1.has_more);
        assert!(p1.next_cursor.is_some());

        // Decode cursor
        let c1 = decode_social_draft_cursor(p1.next_cursor.as_deref().unwrap()).unwrap();
        assert_eq!(c1.guild_id, guild_id);
        assert_eq!(c1.status.as_deref(), Some("draft"));

        // Page 2: limit 2 using cursor
        let cursor_ref = Some((&c1.created_at, &c1.id));
        let p2 = store
            .list_social_drafts_page(guild_id, Some("draft"), 2, cursor_ref)
            .await
            .unwrap();
        assert_eq!(p2.items.len(), 2);
        assert!(!p2.has_more);
        assert!(p2.next_cursor.is_none());

        // Verify all 4 draft items were returned uniquely
        let collected: Vec<Uuid> = p1
            .items
            .iter()
            .chain(p2.items.iter())
            .map(|d| d.id)
            .collect();
        assert_eq!(collected.len(), 4);
        let unique: std::collections::HashSet<Uuid> = collected.iter().copied().collect();
        assert_eq!(unique.len(), 4);

        // Verify status filter: "approved" returns only 2 items
        let approved_page = store
            .list_social_drafts_page(guild_id, Some("approved"), 10, None)
            .await
            .unwrap();
        assert_eq!(approved_page.items.len(), 2);
        assert!(!approved_page.has_more);
        for d in &approved_page.items {
            assert_eq!(d.status, "approved");
        }
    }

    #[tokio::test]
    async fn test_social_drafts_quota_enforcement_and_single_payload_issue_391() {
        let mem = MemoryStore::default();
        let store = Storage::Memory(mem.clone());
        let guild_1 = "social_quota_guild_1";
        let guild_2 = "social_quota_guild_2";

        // Set quota to 2 pending drafts
        mem.set_social_drafts_quota_for_test(Some(2));

        let make_draft = |guild: &str, status: &str| SocialPublicationDraft {
            id: Uuid::new_v4(),
            guild_id: guild.to_string(),
            author_id: "author_1".to_string(),
            content: "Post content".to_string(),
            media_urls: serde_json::json!([]),
            targets: serde_json::json!(["discord"]),
            scheduled_at: None,
            approved_by: None,
            status: status.to_string(),
            created_at: Timestamp::now(),
        };

        // 1 & 2 succeed
        assert!(
            store
                .create_social_draft(make_draft(guild_1, "draft"))
                .await
                .is_ok()
        );
        assert!(
            store
                .create_social_draft(make_draft(guild_1, "draft"))
                .await
                .is_ok()
        );

        // 3rd draft exceeds quota
        let res_3 = store
            .create_social_draft(make_draft(guild_1, "draft"))
            .await;
        assert!(res_3.is_err());
        assert!(res_3.unwrap_err().to_string().contains("quota exceeded"));

        // Already approved draft does not count against pending quota
        assert!(
            store
                .create_social_draft(make_draft(guild_1, "approved"))
                .await
                .is_ok()
        );

        // Multi-tenant isolation: guild_2 can still create drafts
        assert!(
            store
                .create_social_draft(make_draft(guild_2, "draft"))
                .await
                .is_ok()
        );

        // Verify single payload serialization (Issue #391: no duplicate arrays)
        let page = store
            .list_social_drafts_page(guild_1, Some("draft"), 10, None)
            .await
            .unwrap();
        let serialized = serde_json::to_value(&page).unwrap();
        assert!(serialized.get("items").is_some());
        assert!(
            serialized.get("drafts").is_none(),
            "drafts array must not be duplicated in JSON serialization"
        );
        assert!(serialized.get("has_more").is_some());
        assert!(serialized.get("next_cursor").is_some());
    }

    #[tokio::test]
    async fn test_event_voice_queue_config_ready_promotion_and_outbox_issue_394() {
        let store = Storage::memory();
        let guild_id = "111111111111111111";
        let lobby_id = "222222222222222222";
        let target_id = "333333333333333333";

        // 1. Validation of EventVoiceQueueConfig
        let invalid_mode = EventVoiceQueueConfig {
            event_id: Uuid::new_v4(),
            guild_id: guild_id.to_string(),
            enabled: false,
            lobby_channel_id: None,
            target_channel_id: None,
            mode: "invalid_mode".to_string(),
            updated_at: Timestamp::now(),
        };
        assert!(validate_event_voice_queue_config(&invalid_mode).is_err());

        let missing_channels = EventVoiceQueueConfig {
            event_id: Uuid::new_v4(),
            guild_id: guild_id.to_string(),
            enabled: true,
            lobby_channel_id: None,
            target_channel_id: None,
            mode: EVENT_VOICE_MODE_NOTIFY_ONLY.to_string(),
            updated_at: Timestamp::now(),
        };
        assert!(validate_event_voice_queue_config(&missing_channels).is_err());

        let same_channel = EventVoiceQueueConfig {
            event_id: Uuid::new_v4(),
            guild_id: guild_id.to_string(),
            enabled: true,
            lobby_channel_id: Some(lobby_id.to_string()),
            target_channel_id: Some(lobby_id.to_string()),
            mode: EVENT_VOICE_MODE_NOTIFY_ONLY.to_string(),
            updated_at: Timestamp::now(),
        };
        assert!(validate_event_voice_queue_config(&same_channel).is_err());

        let valid_cfg = EventVoiceQueueConfig {
            event_id: Uuid::new_v4(),
            guild_id: guild_id.to_string(),
            enabled: true,
            lobby_channel_id: Some(lobby_id.to_string()),
            target_channel_id: Some(target_id.to_string()),
            mode: EVENT_VOICE_MODE_NOTIFY_ONLY.to_string(),
            updated_at: Timestamp::now(),
        };
        assert!(validate_event_voice_queue_config(&valid_cfg).is_ok());

        // 2. Create scheduled event with capacity = 1
        let now = Timestamp::now();
        let event = store
            .create_scheduled_event(
                guild_id,
                "Voice Raid Night",
                "Testing voice queue",
                now + SignedDuration::from_hours(2),
                None,
                "UTC",
                Some(1),
            )
            .await
            .unwrap();

        // 3. User A joins as main, User B joins as reserve
        let user_a = "444444444444444441";
        let user_b = "444444444444444442";
        let r_a = store.join_event_roster(event.id, user_a).await.unwrap();
        assert_eq!(r_a.role_type, "main");
        let r_b = store.join_event_roster(event.id, user_b).await.unwrap();
        assert_eq!(r_b.role_type, "reserve");

        // 4. Try setting ready before voice queue is enabled -> must fail
        let ready_err = store
            .set_event_voice_member_ready(event.id, user_a, false)
            .await;
        assert!(ready_err.is_err());

        // 5. Configure voice queue on the event
        let mut cfg = valid_cfg;
        cfg.event_id = event.id;
        let saved_cfg = store
            .set_event_voice_queue_config(cfg, Some("admin_user"))
            .await
            .unwrap();
        assert!(saved_cfg.enabled);

        // 6. User A confirms ready -> job of kind notify_ready created
        let (state_a, job_a) = store
            .set_event_voice_member_ready(event.id, user_a, false)
            .await
            .unwrap();
        assert_eq!(state_a.ready_status, EVENT_VOICE_READY_STATUS_READY);
        assert_eq!(state_a.generation, 1);
        assert!(job_a.is_some());
        let job_a = job_a.unwrap();
        assert_eq!(job_a.kind, EVENT_VOICE_JOB_KIND_NOTIFY_READY);
        assert_eq!(job_a.state, EVENT_VOICE_JOB_STATE_PENDING);

        // 7. User B confirms ready -> state is ready, but NO job yet because role is reserve
        let (state_b, job_b) = store
            .set_event_voice_member_ready(event.id, user_b, true)
            .await
            .unwrap();
        assert_eq!(state_b.ready_status, EVENT_VOICE_READY_STATUS_READY);
        assert!(job_b.is_none());

        // 8. Roster view combines roster and voice state
        let roster_states = store
            .list_event_voice_roster_states(event.id)
            .await
            .unwrap();
        assert_eq!(roster_states.len(), 2);
        assert_eq!(roster_states[0].user_id, user_a);
        assert_eq!(roster_states[0].role_type, "main");
        assert_eq!(
            roster_states[0].ready_status,
            EVENT_VOICE_READY_STATUS_READY
        );
        assert_eq!(roster_states[1].user_id, user_b);
        assert_eq!(roster_states[1].role_type, "reserve");

        // 9. Worker 1 claims job
        let claimed_1 = store
            .claim_event_voice_outbox_job("worker_1", SignedDuration::from_secs(30))
            .await
            .unwrap();
        assert!(claimed_1.is_some());
        let c1 = claimed_1.unwrap();
        assert_eq!(c1.id, job_a.id);
        assert_eq!(c1.state, EVENT_VOICE_JOB_STATE_LEASED);
        assert_eq!(c1.lease_owner.as_deref(), Some("worker_1"));

        // Worker 2 cannot claim the same leased job (mutual exclusion / lease active)
        let claimed_2 = store
            .claim_event_voice_outbox_job("worker_2", SignedDuration::from_secs(30))
            .await
            .unwrap();
        assert!(claimed_2.is_none());

        // Worker 1 completes the job
        let completed = store
            .complete_event_voice_outbox_job(c1.id, "worker_1")
            .await
            .unwrap();
        assert!(completed);

        // 10. Cancellation: User A cancels ready
        let canceled_state = store
            .cancel_event_voice_member_ready(event.id, user_a)
            .await
            .unwrap();
        assert_eq!(
            canceled_state.ready_status,
            EVENT_VOICE_READY_STATUS_WAITING
        );
        assert_eq!(canceled_state.generation, 2);

        // 11. Promotion: User A leaves roster -> User B promoted to main -> auto-enqueues notify_ready
        let promoted = store.leave_event_roster(event.id, user_a).await.unwrap();
        assert_eq!(promoted.as_deref(), Some(user_b));

        let claimed_promotion = store
            .claim_event_voice_outbox_job("worker_1", SignedDuration::from_secs(30))
            .await
            .unwrap();
        assert!(claimed_promotion.is_some());
        let cp = claimed_promotion.unwrap();
        assert_eq!(cp.user_id, user_b);
        assert_eq!(cp.kind, EVENT_VOICE_JOB_KIND_NOTIFY_READY);
        assert!(
            store
                .complete_event_voice_outbox_job(cp.id, "worker_1")
                .await
                .unwrap()
        );

        // 12. Auto-move mode: switch mode to auto_move, User B reconfirms ready with consent
        let mut auto_move_cfg = saved_cfg;
        auto_move_cfg.mode = EVENT_VOICE_MODE_AUTO_MOVE.to_string();
        store
            .set_event_voice_queue_config(auto_move_cfg, Some("admin_user"))
            .await
            .unwrap();

        let (_state_b_move, job_b_move) = store
            .set_event_voice_member_ready(event.id, user_b, true)
            .await
            .unwrap();
        assert!(job_b_move.is_some());
        let jbm = job_b_move.unwrap();
        assert_eq!(jbm.kind, EVENT_VOICE_JOB_KIND_MOVE_VOICE);

        // 13. Cascading delete removes config, member states, and outbox jobs
        assert!(
            store
                .delete_scheduled_event(guild_id, event.id)
                .await
                .unwrap()
        );
        assert!(
            store
                .get_event_voice_queue_config(event.id)
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            store
                .get_event_voice_member_state(event.id, user_b)
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            store
                .list_event_voice_roster_states(event.id)
                .await
                .unwrap()
                .is_empty()
        );
        assert!(
            store
                .claim_event_voice_outbox_job("worker_1", SignedDuration::from_secs(30))
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn test_event_voice_outbox_requeue_and_backoff_issue_396() {
        let store = Storage::memory();
        let guild_id = "396111111111111111";
        let user_id = "396222222222222222";
        let lobby_id = "396333333333333333";
        let target_id = "396444444444444444";

        // 1. Create event
        let event = store
            .create_scheduled_event(
                guild_id,
                "Raid Outbox Test",
                "Test requeue, backoff, and terminal state idempotency",
                Timestamp::now() + SignedDuration::from_hours(2),
                None,
                "UTC",
                Some(1),
            )
            .await
            .unwrap();

        // 2. Configure event voice queue
        store
            .set_event_voice_queue_config(
                EventVoiceQueueConfig {
                    event_id: event.id,
                    guild_id: guild_id.to_string(),
                    enabled: true,
                    lobby_channel_id: Some(lobby_id.to_string()),
                    target_channel_id: Some(target_id.to_string()),
                    mode: EVENT_VOICE_MODE_NOTIFY_ONLY.to_string(),
                    updated_at: Timestamp::now(),
                },
                Some("admin_user"),
            )
            .await
            .unwrap();

        // 3. User joins roster as main
        let r_entry = store.join_event_roster(event.id, user_id).await.unwrap();
        assert_eq!(r_entry.role_type, "main");

        // 4. Initial Ready -> creates job of kind notify_ready in pending state
        let (s1, j1) = store
            .set_event_voice_member_ready(event.id, user_id, false)
            .await
            .unwrap();
        assert_eq!(s1.generation, 1);
        assert!(j1.is_some());
        let j1 = j1.unwrap();
        assert_eq!(j1.state, EVENT_VOICE_JOB_STATE_PENDING);

        // 5. Worker claims job -> leased
        let claimed = store
            .claim_event_voice_outbox_job("worker_alpha", SignedDuration::from_secs(30))
            .await
            .unwrap();
        assert!(claimed.is_some());
        let c = claimed.unwrap();
        assert_eq!(c.id, j1.id);
        assert_eq!(c.state, EVENT_VOICE_JOB_STATE_LEASED);

        // 6. Ready while leased -> does not steal lease, does not create duplicate
        let (_s_leased, j_leased) = store
            .set_event_voice_member_ready(event.id, user_id, false)
            .await
            .unwrap();
        assert!(j_leased.is_some());
        let jl = j_leased.unwrap();
        assert_eq!(jl.id, j1.id);
        assert_eq!(jl.state, EVENT_VOICE_JOB_STATE_LEASED);
        assert_eq!(jl.lease_owner.as_deref(), Some("worker_alpha"));

        // 7. Worker fails job with backoff (e.g. 429 rate limit, 60 seconds retry delay)
        let failed_with_delay = store
            .fail_event_voice_outbox_job(
                c.id,
                "worker_alpha",
                "Rate limited 429",
                Some(SignedDuration::from_secs(60)),
            )
            .await
            .unwrap();
        assert!(failed_with_delay);

        // Multiple Ready calls during delayed pending DO NOT advance next_attempt_at or bypass backoff!
        for _ in 0..5 {
            let (_s_p, j_p) = store
                .set_event_voice_member_ready(event.id, user_id, false)
                .await
                .unwrap();
            let jp = j_p.unwrap();
            assert_eq!(jp.state, EVENT_VOICE_JOB_STATE_PENDING);
            assert!(jp.next_attempt_at > Timestamp::now() + SignedDuration::from_secs(50));
        }

        // Claim cannot pick up the job before backoff expires
        let early_claim = store
            .claim_event_voice_outbox_job("worker_beta", SignedDuration::from_secs(30))
            .await
            .unwrap();
        assert!(early_claim.is_none());

        // 8. Cancel ready -> increments generation to 2, transitions to waiting
        let canceled = store
            .cancel_event_voice_member_ready(event.id, user_id)
            .await
            .unwrap();
        assert_eq!(canceled.generation, 2);
        assert_eq!(canceled.ready_status, EVENT_VOICE_READY_STATUS_WAITING);

        // 9. Ready on generation 2 creates exactly one new job
        let (s2, j2) = store
            .set_event_voice_member_ready(event.id, user_id, false)
            .await
            .unwrap();
        assert_eq!(s2.generation, 2);
        assert!(j2.is_some());
        let j2 = j2.unwrap();
        assert_eq!(j2.generation, 2);
        assert_eq!(j2.state, EVENT_VOICE_JOB_STATE_PENDING);
        assert_ne!(j2.id, j1.id);

        // Claim gen 2 job
        let claimed_gen2 = store
            .claim_event_voice_outbox_job("worker_gamma", SignedDuration::from_secs(30))
            .await
            .unwrap();
        assert!(claimed_gen2.is_some());
        let cg2 = claimed_gen2.unwrap();

        // Worker completes gen 2 job -> transitions to 'done'
        let completed = store
            .complete_event_voice_outbox_job(cg2.id, "worker_gamma")
            .await
            .unwrap();
        assert!(completed);

        // Ready after done within same generation does NOT emit another job and keeps state done
        let (_s_done, j_done) = store
            .set_event_voice_member_ready(event.id, user_id, false)
            .await
            .unwrap();
        assert!(j_done.is_some());
        let jd = j_done.unwrap();
        assert_eq!(jd.id, cg2.id);
        assert_eq!(jd.state, EVENT_VOICE_JOB_STATE_DONE);

        // No new job to claim
        assert!(
            store
                .claim_event_voice_outbox_job("worker_gamma", SignedDuration::from_secs(30))
                .await
                .unwrap()
                .is_none()
        );

        // 10. Cancel ready again -> generation 3
        let canceled_gen3 = store
            .cancel_event_voice_member_ready(event.id, user_id)
            .await
            .unwrap();
        assert_eq!(canceled_gen3.generation, 3);

        // 11. Ready on generation 3
        let (s3, j3) = store
            .set_event_voice_member_ready(event.id, user_id, false)
            .await
            .unwrap();
        assert_eq!(s3.generation, 3);
        assert!(j3.is_some());
        let j3 = j3.unwrap();
        assert_eq!(j3.generation, 3);
        assert_eq!(j3.state, EVENT_VOICE_JOB_STATE_PENDING);

        // Claim gen 3 job
        let claimed_gen3 = store
            .claim_event_voice_outbox_job("worker_delta", SignedDuration::from_secs(30))
            .await
            .unwrap();
        assert!(claimed_gen3.is_some());
        let cg3 = claimed_gen3.unwrap();

        // Worker fails gen 3 job permanently (retry_delay = None) -> state becomes 'failed'
        let failed_perm = store
            .fail_event_voice_outbox_job(
                cg3.id,
                "worker_delta",
                "Channel permissions missing",
                None,
            )
            .await
            .unwrap();
        assert!(failed_perm);

        // While failed, claim yields None
        assert!(
            store
                .claim_event_voice_outbox_job("worker_delta", SignedDuration::from_secs(30))
                .await
                .unwrap()
                .is_none()
        );

        // 12. Conscious user Ready after failed -> successfully requeues to pending!
        let (s_requeue, j_requeue) = store
            .set_event_voice_member_ready(event.id, user_id, false)
            .await
            .unwrap();
        assert_eq!(s_requeue.generation, 3);
        assert!(j_requeue.is_some());
        let jr = j_requeue.unwrap();
        assert_eq!(jr.id, cg3.id); // Same natural record updated in-place without duplicates
        assert_eq!(jr.state, EVENT_VOICE_JOB_STATE_PENDING);
        assert!(jr.last_error.is_none());
        assert!(jr.lease_owner.is_none());
        assert!(jr.lease_until.is_none());

        // Now claim immediately picks it up!
        let claimed_requeued = store
            .claim_event_voice_outbox_job("worker_delta", SignedDuration::from_secs(30))
            .await
            .unwrap();
        assert!(claimed_requeued.is_some());
        let cr = claimed_requeued.unwrap();
        assert_eq!(cr.id, cg3.id);
        assert_eq!(cr.state, EVENT_VOICE_JOB_STATE_LEASED);
    }

    #[tokio::test]
    async fn test_workflow_definitions_validation_quota_and_pagination_issue_395() {
        let store = Storage::memory();
        let guild_id = "999888777666555";
        let other_guild_id = "111222333444555";

        // 1. Validation: empty name -> error
        let empty_name_res = store
            .create_workflow_definition(
                WorkflowDefinition {
                    id: Uuid::new_v4(),
                    guild_id: guild_id.to_string(),
                    name: "   ".to_string(),
                    dag_nodes: serde_json::json!([
                        { "id": "t1", "node_type": "trigger", "config": {} }
                    ]),
                    dag_edges: serde_json::json!([]),
                    is_active: true,
                    version: 1,
                    created_at: Timestamp::now(),
                    updated_at: Timestamp::now(),
                },
                Some("admin_user"),
            )
            .await;
        assert!(empty_name_res.is_err());

        // 2. Validation: name > 120 chars -> error
        let long_name_res = store
            .create_workflow_definition(
                WorkflowDefinition {
                    id: Uuid::new_v4(),
                    guild_id: guild_id.to_string(),
                    name: "w".repeat(121),
                    dag_nodes: serde_json::json!([
                        { "id": "t1", "node_type": "trigger", "config": {} }
                    ]),
                    dag_edges: serde_json::json!([]),
                    is_active: true,
                    version: 1,
                    created_at: Timestamp::now(),
                    updated_at: Timestamp::now(),
                },
                Some("admin_user"),
            )
            .await;
        assert!(long_name_res.is_err());

        // 3. Validation: node.id with invalid characters / whitespace -> error
        let invalid_node_id_res = store
            .create_workflow_definition(
                WorkflowDefinition {
                    id: Uuid::new_v4(),
                    guild_id: guild_id.to_string(),
                    name: "Invalid Node".to_string(),
                    dag_nodes: serde_json::json!([
                        { "id": "t1 space", "node_type": "trigger", "config": {} }
                    ]),
                    dag_edges: serde_json::json!([]),
                    is_active: true,
                    version: 1,
                    created_at: Timestamp::now(),
                    updated_at: Timestamp::now(),
                },
                Some("admin_user"),
            )
            .await;
        assert!(invalid_node_id_res.is_err());

        // 4. Validation: node.config > 8 KiB -> error
        let huge_config = "x".repeat(8193);
        let huge_config_res = store
            .create_workflow_definition(
                WorkflowDefinition {
                    id: Uuid::new_v4(),
                    guild_id: guild_id.to_string(),
                    name: "Huge Config".to_string(),
                    dag_nodes: serde_json::json!([
                        { "id": "t1", "node_type": "trigger", "config": { "payload": huge_config } }
                    ]),
                    dag_edges: serde_json::json!([]),
                    is_active: true,
                    version: 1,
                    created_at: Timestamp::now(),
                    updated_at: Timestamp::now(),
                },
                Some("admin_user"),
            )
            .await;
        assert!(huge_config_res.is_err());

        // 5. Validation: cyclic DAG -> error
        let cyclic_res = store
            .create_workflow_definition(
                WorkflowDefinition {
                    id: Uuid::new_v4(),
                    guild_id: guild_id.to_string(),
                    name: "Cyclic Workflow".to_string(),
                    dag_nodes: serde_json::json!([
                        { "id": "a", "node_type": "trigger", "config": {} },
                        { "id": "b", "node_type": "action", "config": {} }
                    ]),
                    dag_edges: serde_json::json!([
                        { "from": "a", "to": "b" },
                        { "from": "b", "to": "a" }
                    ]),
                    is_active: true,
                    version: 1,
                    created_at: Timestamp::now(),
                    updated_at: Timestamp::now(),
                },
                Some("admin_user"),
            )
            .await;
        assert!(cyclic_res.is_err());

        // Verify NO audit events recorded for validation errors
        let initial_audits = store.list_audit_events(guild_id, 10).await.unwrap();
        assert!(initial_audits.is_empty());

        // 6. Quota count enforcement: set quota to (2, 100_000)
        store.set_workflows_quota_for_test(Some((2, 100_000)));

        let wf1 = store
            .create_workflow_definition(
                WorkflowDefinition {
                    id: Uuid::new_v4(),
                    guild_id: guild_id.to_string(),
                    name: "  Workflow 1  ".to_string(), // verify whitespace trimming
                    dag_nodes: serde_json::json!([
                        { "id": "t1", "node_type": "trigger", "config": {} }
                    ]),
                    dag_edges: serde_json::json!([]),
                    is_active: true,
                    version: 1,
                    created_at: Timestamp::now(),
                    updated_at: Timestamp::now(),
                },
                Some("admin_user"),
            )
            .await
            .expect("wf1 created");
        assert_eq!(wf1.name, "Workflow 1");

        let wf2 = store
            .create_workflow_definition(
                WorkflowDefinition {
                    id: Uuid::new_v4(),
                    guild_id: guild_id.to_string(),
                    name: "Workflow 2".to_string(),
                    dag_nodes: serde_json::json!([
                        { "id": "t1", "node_type": "trigger", "config": {} }
                    ]),
                    dag_edges: serde_json::json!([]),
                    is_active: true,
                    version: 1,
                    created_at: Timestamp::now() + SignedDuration::from_secs(1),
                    updated_at: Timestamp::now(),
                },
                Some("admin_user"),
            )
            .await
            .expect("wf2 created");

        // 3rd workflow in guild_id exceeds count quota
        let wf3_res = store
            .create_workflow_definition(
                WorkflowDefinition {
                    id: Uuid::new_v4(),
                    guild_id: guild_id.to_string(),
                    name: "Workflow 3".to_string(),
                    dag_nodes: serde_json::json!([
                        { "id": "t1", "node_type": "trigger", "config": {} }
                    ]),
                    dag_edges: serde_json::json!([]),
                    is_active: true,
                    version: 1,
                    created_at: Timestamp::now(),
                    updated_at: Timestamp::now(),
                },
                Some("admin_user"),
            )
            .await;
        assert!(wf3_res.is_err());

        // Multi-tenant isolation: other_guild_id can still create up to its quota
        let other_wf = store
            .create_workflow_definition(
                WorkflowDefinition {
                    id: Uuid::new_v4(),
                    guild_id: other_guild_id.to_string(),
                    name: "Other Guild WF".to_string(),
                    dag_nodes: serde_json::json!([
                        { "id": "t1", "node_type": "trigger", "config": {} }
                    ]),
                    dag_edges: serde_json::json!([]),
                    is_active: true,
                    version: 1,
                    created_at: Timestamp::now(),
                    updated_at: Timestamp::now(),
                },
                Some("other_admin"),
            )
            .await
            .expect("other guild wf created");
        assert_eq!(other_wf.guild_id, other_guild_id);

        // 7. Keyset pagination test: populate 5 workflows
        store.set_workflows_quota_for_test(Some((10, 500_000)));
        let mut created_ids = vec![wf1.id, wf2.id];
        let base_time = Timestamp::now();
        for i in 3..=5 {
            let wf = store
                .create_workflow_definition(
                    WorkflowDefinition {
                        id: Uuid::new_v4(),
                        guild_id: guild_id.to_string(),
                        name: format!("Workflow {i}"),
                        dag_nodes: serde_json::json!([
                            { "id": "t1", "node_type": "trigger", "config": {} }
                        ]),
                        dag_edges: serde_json::json!([]),
                        is_active: true,
                        version: 1,
                        created_at: base_time + SignedDuration::from_secs(i as i64),
                        updated_at: Timestamp::now(),
                    },
                    Some("admin_user"),
                )
                .await
                .unwrap();
            created_ids.push(wf.id);
        }

        // Page 1: limit 2
        let page1 = store
            .list_workflow_definitions_page(guild_id, 2, None)
            .await
            .unwrap();
        assert_eq!(page1.items.len(), 2);
        assert!(page1.has_more);
        assert!(page1.next_cursor.is_some());
        let cur1 = page1.next_cursor.unwrap();

        // Page 2: limit 2 with cur1
        let page2 = store
            .list_workflow_definitions_page(guild_id, 2, Some(&cur1))
            .await
            .unwrap();
        assert_eq!(page2.items.len(), 2);
        assert!(page2.has_more);
        let cur2 = page2.next_cursor.unwrap();

        // Page 3: limit 2 with cur2 -> 1 item, has_more = false
        let page3 = store
            .list_workflow_definitions_page(guild_id, 2, Some(&cur2))
            .await
            .unwrap();
        assert_eq!(page3.items.len(), 1);
        assert!(!page3.has_more);
        assert!(page3.next_cursor.is_none());

        // Cross-guild cursor tamper rejection
        let foreign_cur = encode_workflow_definition_cursor(other_guild_id, &base_time, &wf1.id);
        let tamper_err = store
            .list_workflow_definitions_page(guild_id, 2, Some(&foreign_cur))
            .await;
        assert!(tamper_err.is_err());

        // 8. Deletion & quota slot reclamation:
        // Set quota to (5, 500_000) -> currently 5 exist, adding 6th fails
        store.set_workflows_quota_for_test(Some((5, 500_000)));
        let over_quota = store
            .create_workflow_definition(
                WorkflowDefinition {
                    id: Uuid::new_v4(),
                    guild_id: guild_id.to_string(),
                    name: "Workflow 6".to_string(),
                    dag_nodes: serde_json::json!([
                        { "id": "t1", "node_type": "trigger", "config": {} }
                    ]),
                    dag_edges: serde_json::json!([]),
                    is_active: true,
                    version: 1,
                    created_at: Timestamp::now(),
                    updated_at: Timestamp::now(),
                },
                Some("admin_user"),
            )
            .await;
        assert!(over_quota.is_err());

        // Cross-guild delete attempt -> returns false
        let foreign_del = store
            .delete_workflow_definition(other_guild_id, wf1.id, Some("admin_user"))
            .await
            .unwrap();
        assert!(!foreign_del);

        // Record a mock workflow run for wf1 to verify cascading delete
        let _run = store
            .record_workflow_run(WorkflowRunExecution {
                id: Uuid::new_v4(),
                workflow_id: wf1.id,
                guild_id: guild_id.to_string(),
                trigger_event: "manual".to_string(),
                status: "success".to_string(),
                logs: serde_json::json!([]),
                created_at: Timestamp::now(),
            })
            .await
            .unwrap();

        // Delete wf1 in guild_id -> returns true
        let del_ok = store
            .delete_workflow_definition(guild_id, wf1.id, Some("admin_user"))
            .await
            .unwrap();
        assert!(del_ok);

        // wf1 is gone
        assert!(
            store
                .get_workflow_definition(wf1.id)
                .await
                .unwrap()
                .is_none()
        );

        // Now creating a new workflow succeeds because quota slot was freed!
        let reclaimed = store
            .create_workflow_definition(
                WorkflowDefinition {
                    id: Uuid::new_v4(),
                    guild_id: guild_id.to_string(),
                    name: "Workflow Reclaimed".to_string(),
                    dag_nodes: serde_json::json!([
                        { "id": "t1", "node_type": "trigger", "config": {} }
                    ]),
                    dag_edges: serde_json::json!([]),
                    is_active: true,
                    version: 1,
                    created_at: Timestamp::now(),
                    updated_at: Timestamp::now(),
                },
                Some("admin_user"),
            )
            .await;
        assert!(reclaimed.is_ok());

        // 9. Atomic rollback on audit failure (Issue #397)
        store.set_workflows_quota_for_test(Some((10, 500_000)));
        store.inject_audit_failure(true);
        let audit_fail_wf_id = Uuid::new_v4();
        let audit_fail_res = store
            .create_workflow_definition(
                WorkflowDefinition {
                    id: audit_fail_wf_id,
                    guild_id: guild_id.to_string(),
                    name: "Workflow Audit Fail".to_string(),
                    dag_nodes: serde_json::json!([
                        { "id": "t1", "node_type": "trigger", "config": {} }
                    ]),
                    dag_edges: serde_json::json!([]),
                    is_active: true,
                    version: 1,
                    created_at: Timestamp::now(),
                    updated_at: Timestamp::now(),
                },
                Some("admin_user"),
            )
            .await;
        assert!(audit_fail_res.is_err());
        assert_eq!(
            audit_fail_res.unwrap_err().to_string(),
            "simulated audit failure"
        );
        // Workflow MUST NOT exist (atomic fail-closed / rollback)
        assert!(
            store
                .get_workflow_definition(audit_fail_wf_id)
                .await
                .unwrap()
                .is_none()
        );
        store.inject_audit_failure(false);

        // Verify that successful workflows generated exact audit events
        let audits = store.list_audit_events(guild_id, 50).await.unwrap();
        let created_audits: Vec<_> = audits
            .iter()
            .filter(|a| a.event == "workflow_created")
            .collect();
        assert!(!created_audits.is_empty());
        for a in &created_audits {
            assert_eq!(a.module_id, "workflow_builder");
            assert_eq!(a.actor_id.as_deref(), Some("admin_user"));
            assert!(a.data.get("workflow_id").is_some());
            assert!(a.data.get("workflow_name").is_some());
        }

        // 10. Reset quota override
        store.set_workflows_quota_for_test(None);
    }

    #[tokio::test]
    async fn test_event_voice_queue_config_atomic_audit_and_rollback_issue_398() {
        let store = Storage::memory();
        let guild_id = "398111111111111111";
        let other_guild_id = "398222222222222222";
        let lobby_id = "398333333333333333";
        let target_id = "398444444444444444";
        let actor = "admin_actor_398";

        // Create scheduled event
        let event = store
            .create_scheduled_event(
                guild_id,
                "Voice Audit Event",
                "Testing atomic audit logging on voice queue config",
                Timestamp::now() + SignedDuration::from_hours(2),
                None,
                "UTC",
                Some(10),
            )
            .await
            .unwrap();

        // 1. Validation failure: invalid mode -> error, no config saved, no audit
        let invalid_cfg = EventVoiceQueueConfig {
            event_id: event.id,
            guild_id: guild_id.to_string(),
            enabled: true,
            lobby_channel_id: Some(lobby_id.to_string()),
            target_channel_id: Some(target_id.to_string()),
            mode: "teleport_now".to_string(),
            updated_at: Timestamp::now(),
        };
        let val_err = store
            .set_event_voice_queue_config(invalid_cfg, Some(actor))
            .await;
        assert!(val_err.is_err());
        assert!(
            store
                .get_event_voice_queue_config(event.id)
                .await
                .unwrap()
                .is_none()
        );
        let audits = store.list_audit_events(guild_id, 10).await.unwrap();
        assert!(audits.is_empty());

        // 2. Guild mismatch failure -> error, no config saved, no audit
        let mismatch_cfg = EventVoiceQueueConfig {
            event_id: event.id,
            guild_id: other_guild_id.to_string(),
            enabled: true,
            lobby_channel_id: Some(lobby_id.to_string()),
            target_channel_id: Some(target_id.to_string()),
            mode: EVENT_VOICE_MODE_NOTIFY_ONLY.to_string(),
            updated_at: Timestamp::now(),
        };
        let mis_err = store
            .set_event_voice_queue_config(mismatch_cfg, Some(actor))
            .await;
        assert!(mis_err.is_err());
        assert!(
            store
                .get_event_voice_queue_config(event.id)
                .await
                .unwrap()
                .is_none()
        );
        let audits = store.list_audit_events(guild_id, 10).await.unwrap();
        assert!(audits.is_empty());

        // 3. Simulated audit failure: inject_audit_failure(true) -> fail-closed rollback!
        store.inject_audit_failure(true);
        let valid_cfg = EventVoiceQueueConfig {
            event_id: event.id,
            guild_id: guild_id.to_string(),
            enabled: true,
            lobby_channel_id: Some(lobby_id.to_string()),
            target_channel_id: Some(target_id.to_string()),
            mode: EVENT_VOICE_MODE_AUTO_MOVE.to_string(),
            updated_at: Timestamp::now(),
        };
        let audit_fail_err = store
            .set_event_voice_queue_config(valid_cfg.clone(), Some(actor))
            .await;
        assert!(audit_fail_err.is_err());
        assert_eq!(
            audit_fail_err.unwrap_err().to_string(),
            "simulated audit failure"
        );
        // Configuration MUST NOT be persisted when audit fails
        assert!(
            store
                .get_event_voice_queue_config(event.id)
                .await
                .unwrap()
                .is_none()
        );
        store.inject_audit_failure(false);

        // 4. Successful configuration update -> atomic persistence and exactly one config_updated audit event
        let saved = store
            .set_event_voice_queue_config(valid_cfg, Some(actor))
            .await
            .unwrap();
        assert!(saved.enabled);
        assert_eq!(saved.mode, EVENT_VOICE_MODE_AUTO_MOVE);

        let retrieved = store
            .get_event_voice_queue_config(event.id)
            .await
            .unwrap()
            .expect("config must exist");
        assert_eq!(retrieved.mode, EVENT_VOICE_MODE_AUTO_MOVE);

        let audits_after = store.list_audit_events(guild_id, 10).await.unwrap();
        assert_eq!(audits_after.len(), 1);
        let audit_entry = &audits_after[0];
        assert_eq!(audit_entry.module_id, "event_voice_queue");
        assert_eq!(audit_entry.event, "config_updated");
        assert_eq!(audit_entry.actor_id.as_deref(), Some(actor));
        assert_eq!(audit_entry.data["event_id"], event.id.to_string());
        assert_eq!(audit_entry.data["enabled"], true);
        assert_eq!(audit_entry.data["mode"], EVENT_VOICE_MODE_AUTO_MOVE);
        assert_eq!(audit_entry.data["lobby_channel_id"], lobby_id);
        assert_eq!(audit_entry.data["target_channel_id"], target_id);
        assert_eq!(audit_entry.data["actor_id"], actor);
    }

    #[test]
    fn test_marketplace_package_validation_issue_404() {
        let valid_hash = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        let valid_pkg = PluginMarketplacePackage {
            id: Uuid::new_v4(),
            plugin_id: "valid_plugin-123_test".to_string(),
            name: "Valid Plugin Name".to_string(),
            version: "1.0.0".to_string(),
            author: "author_user_123".to_string(),
            sha256_hash: valid_hash.to_string(),
            manifest: serde_json::json!({"id": "valid_plugin-123_test", "version": "1.0.0"}),
            is_verified: false,
            created_at: Timestamp::now(),
        };

        // 1. Valid package passes
        assert!(validate_marketplace_package_input(&valid_pkg).is_ok());

        // 2. plugin_id validations:
        let mut pkg = valid_pkg.clone();
        pkg.plugin_id = "".to_string();
        assert!(validate_marketplace_package_input(&pkg).is_err());

        pkg.plugin_id = "a".repeat(65);
        assert!(validate_marketplace_package_input(&pkg).is_err());

        pkg.plugin_id = "Plugin_Uppercase".to_string();
        assert!(validate_marketplace_package_input(&pkg).is_err());

        pkg.plugin_id = "plugin with spaces".to_string();
        assert!(validate_marketplace_package_input(&pkg).is_err());

        pkg.plugin_id = "plugin$invalid#chars!".to_string();
        assert!(validate_marketplace_package_input(&pkg).is_err());

        // 3. name validations:
        let mut pkg = valid_pkg.clone();
        pkg.name = "".to_string();
        assert!(validate_marketplace_package_input(&pkg).is_err());

        pkg.name = "n".repeat(121);
        assert!(validate_marketplace_package_input(&pkg).is_err());

        pkg.name = "Control\x00Name".to_string();
        assert!(validate_marketplace_package_input(&pkg).is_err());

        // 4. version validations:
        let mut pkg = valid_pkg.clone();
        pkg.version = "".to_string();
        assert!(validate_marketplace_package_input(&pkg).is_err());

        pkg.version = "1.0.0 with spaces".to_string();
        assert!(validate_marketplace_package_input(&pkg).is_err());

        pkg.version = "v".repeat(65);
        assert!(validate_marketplace_package_input(&pkg).is_err());

        // 5. author validations:
        let mut pkg = valid_pkg.clone();
        pkg.author = "".to_string();
        assert!(validate_marketplace_package_input(&pkg).is_err());

        pkg.author = "a".repeat(65);
        assert!(validate_marketplace_package_input(&pkg).is_err());

        pkg.author = "Author\x07Bell".to_string();
        assert!(validate_marketplace_package_input(&pkg).is_err());

        // 6. sha256_hash validations:
        let mut pkg = valid_pkg.clone();
        pkg.sha256_hash = "".to_string();
        assert!(validate_marketplace_package_input(&pkg).is_err());

        pkg.sha256_hash = "h".repeat(65);
        assert!(validate_marketplace_package_input(&pkg).is_err());

        pkg.sha256_hash = "hash with spaces".to_string();
        assert!(validate_marketplace_package_input(&pkg).is_err());

        // 7. manifest validations:
        let mut pkg = valid_pkg.clone();
        pkg.manifest = serde_json::json!(["array", "not", "object"]);
        assert!(validate_marketplace_package_input(&pkg).is_err());

        pkg.manifest = serde_json::Value::Null;
        assert!(validate_marketplace_package_input(&pkg).is_err());

        // Manifest over 16 KiB limit (16384 bytes)
        let big_blob = "x".repeat(17 * 1024);
        pkg.manifest = serde_json::json!({"bloat": big_blob});
        assert!(validate_marketplace_package_input(&pkg).is_err());
    }

    #[tokio::test]
    async fn test_marketplace_package_pagination_and_storage_issue_404() {
        let store = Storage::memory();
        let valid_hash = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

        // Initial point lookup on empty store returns None
        assert!(
            store
                .get_marketplace_package("pkg-001")
                .await
                .unwrap()
                .is_none()
        );

        let base_time = Timestamp::now();
        let mut created_ids = Vec::new();
        for i in 1..=5 {
            let pkg = PluginMarketplacePackage {
                id: Uuid::new_v4(),
                plugin_id: format!("plugin-item-{:03}", i),
                name: format!("Package {:03}", i),
                version: "1.0.0".to_string(),
                author: "publisher_alpha".to_string(),
                sha256_hash: valid_hash.to_string(),
                manifest: serde_json::json!({"id": format!("plugin-item-{:03}", i)}),
                is_verified: false,
                created_at: base_time + SignedDuration::from_secs(i as i64),
            };
            let published = store.publish_marketplace_package(pkg).await.unwrap();
            created_ids.push(published.id);
        }

        // Point lookup for existing package
        let item1 = store
            .get_marketplace_package("plugin-item-001")
            .await
            .unwrap();
        assert!(item1.is_some());
        assert_eq!(item1.unwrap().plugin_id, "plugin-item-001");

        // Page 1: limit 2
        let page1 = store.list_marketplace_packages_page(2, None).await.unwrap();
        assert_eq!(page1.packages.len(), 2);
        assert!(page1.next_cursor.is_some());
        assert_eq!(page1.packages[0].plugin_id, "plugin-item-005");
        assert_eq!(page1.packages[1].plugin_id, "plugin-item-004");
        let cur1 = page1.next_cursor.as_deref().unwrap();

        // Page 2: limit 2 with cur1
        let page2 = store
            .list_marketplace_packages_page(2, Some(cur1))
            .await
            .unwrap();
        assert_eq!(page2.packages.len(), 2);
        assert!(page2.next_cursor.is_some());
        assert_eq!(page2.packages[0].plugin_id, "plugin-item-003");
        assert_eq!(page2.packages[1].plugin_id, "plugin-item-002");
        let cur2 = page2.next_cursor.as_deref().unwrap();

        // Page 3: limit 2 with cur2 -> 1 item, no next cursor
        let page3 = store
            .list_marketplace_packages_page(2, Some(cur2))
            .await
            .unwrap();
        assert_eq!(page3.packages.len(), 1);
        assert!(page3.next_cursor.is_none());
        assert_eq!(page3.packages[0].plugin_id, "plugin-item-001");

        // Malformed cursor returns error
        assert!(
            store
                .list_marketplace_packages_page(2, Some("invalid-base64-not-v1"))
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn test_marketplace_package_quota_and_author_isolation_issue_404() {
        let store = Storage::memory();
        let valid_hash = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

        // Set test quota to 2 packages per author
        store.set_marketplace_quota_for_test(Some(2));

        let user_a = "publisher_a";
        let user_b = "publisher_b";

        // User A publishes package 1 -> ok
        let pkg_a1 = PluginMarketplacePackage {
            id: Uuid::new_v4(),
            plugin_id: "plugin-a-one".to_string(),
            name: "Plugin A1".to_string(),
            version: "1.0.0".to_string(),
            author: user_a.to_string(),
            sha256_hash: valid_hash.to_string(),
            manifest: serde_json::json!({"id": "plugin-a-one"}),
            is_verified: false,
            created_at: Timestamp::now(),
        };
        assert!(store.publish_marketplace_package(pkg_a1).await.is_ok());

        // User A publishes package 2 -> ok
        let pkg_a2 = PluginMarketplacePackage {
            id: Uuid::new_v4(),
            plugin_id: "plugin-a-two".to_string(),
            name: "Plugin A2".to_string(),
            version: "1.0.0".to_string(),
            author: user_a.to_string(),
            sha256_hash: valid_hash.to_string(),
            manifest: serde_json::json!({"id": "plugin-a-two"}),
            is_verified: false,
            created_at: Timestamp::now(),
        };
        assert!(store.publish_marketplace_package(pkg_a2).await.is_ok());

        // User A publishes package 3 (new package) -> QUOTA EXCEEDED
        let pkg_a3 = PluginMarketplacePackage {
            id: Uuid::new_v4(),
            plugin_id: "plugin-a-three".to_string(),
            name: "Plugin A3".to_string(),
            version: "1.0.0".to_string(),
            author: user_a.to_string(),
            sha256_hash: valid_hash.to_string(),
            manifest: serde_json::json!({"id": "plugin-a-three"}),
            is_verified: false,
            created_at: Timestamp::now(),
        };
        let err_a3 = store.publish_marketplace_package(pkg_a3).await;
        assert!(err_a3.is_err());
        assert!(err_a3.unwrap_err().to_string().contains("quota exceeded"));

        // User B publishes package 1 -> OK (publisher quota is isolated per author)
        let pkg_b1 = PluginMarketplacePackage {
            id: Uuid::new_v4(),
            plugin_id: "plugin-b-one".to_string(),
            name: "Plugin B1".to_string(),
            version: "1.0.0".to_string(),
            author: user_b.to_string(),
            sha256_hash: valid_hash.to_string(),
            manifest: serde_json::json!({"id": "plugin-b-one"}),
            is_verified: false,
            created_at: Timestamp::now(),
        };
        assert!(store.publish_marketplace_package(pkg_b1).await.is_ok());

        // User A re-publishes existing package 1 with new version -> OK (does not consume new slot)
        let pkg_a1_v2 = PluginMarketplacePackage {
            id: Uuid::new_v4(),
            plugin_id: "plugin-a-one".to_string(),
            name: "Plugin A1 Updated".to_string(),
            version: "1.1.0".to_string(),
            author: user_a.to_string(),
            sha256_hash: valid_hash.to_string(),
            manifest: serde_json::json!({"id": "plugin-a-one", "version": "1.1.0"}),
            is_verified: false,
            created_at: Timestamp::now(),
        };
        assert!(store.publish_marketplace_package(pkg_a1_v2).await.is_ok());

        // User B attempts to publish/modify package owned by User A -> 403 / Err
        let pkg_b_tamper = PluginMarketplacePackage {
            id: Uuid::new_v4(),
            plugin_id: "plugin-a-one".to_string(),
            name: "Plugin Tampered".to_string(),
            version: "2.0.0".to_string(),
            author: user_b.to_string(),
            sha256_hash: valid_hash.to_string(),
            manifest: serde_json::json!({"id": "plugin-a-one"}),
            is_verified: false,
            created_at: Timestamp::now(),
        };
        let tamper_err = store.publish_marketplace_package(pkg_b_tamper).await;
        assert!(tamper_err.is_err());
        assert!(
            tamper_err
                .unwrap_err()
                .to_string()
                .contains("cannot modify a package published by another author")
        );

        // Reset test quota
        store.set_marketplace_quota_for_test(None);
    }

    #[tokio::test]
    async fn test_marketplace_package_update_preserves_identity_and_pagination_issue_406() {
        let store = Storage::memory();
        let valid_hash = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        let base_time = Timestamp::now();

        // 1. Publish pkg-a at t0
        let orig_id_a = Uuid::new_v4();
        let time_a = base_time;
        let pkg_a = PluginMarketplacePackage {
            id: orig_id_a,
            plugin_id: "pkg-a".to_string(),
            name: "Package A".to_string(),
            version: "1.0.0".to_string(),
            author: "dev_author".to_string(),
            sha256_hash: valid_hash.to_string(),
            manifest: serde_json::json!({"id": "pkg-a", "version": "1.0.0"}),
            is_verified: true,
            created_at: time_a,
        };
        let res_a = store.publish_marketplace_package(pkg_a).await.unwrap();
        assert_eq!(res_a.id, orig_id_a);
        assert_eq!(res_a.created_at, time_a);
        assert!(res_a.is_verified);

        // 2. Publish pkg-b at t0 + 1s
        let orig_id_b = Uuid::new_v4();
        let time_b = base_time + SignedDuration::from_secs(1);
        let pkg_b = PluginMarketplacePackage {
            id: orig_id_b,
            plugin_id: "pkg-b".to_string(),
            name: "Package B".to_string(),
            version: "1.0.0".to_string(),
            author: "dev_author".to_string(),
            sha256_hash: valid_hash.to_string(),
            manifest: serde_json::json!({"id": "pkg-b", "version": "1.0.0"}),
            is_verified: true,
            created_at: time_b,
        };
        let res_b = store.publish_marketplace_package(pkg_b).await.unwrap();
        assert_eq!(res_b.id, orig_id_b);

        // 3. Page 1 (limit 1) returns pkg-b
        let page1 = store.list_marketplace_packages_page(1, None).await.unwrap();
        assert_eq!(page1.packages.len(), 1);
        assert_eq!(page1.packages[0].plugin_id, "pkg-b");
        assert!(page1.next_cursor.is_some());
        let cursor_after_b = page1.next_cursor.unwrap();

        // 4. Update pkg-a to version 2.0.0 with a new UUID and newer timestamp t0 + 2s
        let new_attempted_id = Uuid::new_v4();
        let time_update = base_time + SignedDuration::from_secs(2);
        let pkg_a_v2 = PluginMarketplacePackage {
            id: new_attempted_id,
            plugin_id: "pkg-a".to_string(),
            name: "Package A Updated".to_string(),
            version: "2.0.0".to_string(),
            author: "dev_author".to_string(),
            sha256_hash: valid_hash.to_string(),
            manifest: serde_json::json!({"id": "pkg-a", "version": "2.0.0"}),
            is_verified: false,
            created_at: time_update,
        };
        let updated_res = store.publish_marketplace_package(pkg_a_v2).await.unwrap();
        // ID and created_at MUST be preserved from original pkg-a (parity with PostgreSQL)
        assert_eq!(updated_res.id, orig_id_a);
        assert_eq!(updated_res.created_at, time_a);
        assert_eq!(updated_res.version, "2.0.0");
        assert_eq!(updated_res.name, "Package A Updated");
        assert!(!updated_res.is_verified);

        // 5. Page 2 under cursor_after_b MUST STILL return pkg-a! (not lost due to timestamp shift)
        let page2 = store
            .list_marketplace_packages_page(1, Some(&cursor_after_b))
            .await
            .unwrap();
        assert_eq!(page2.packages.len(), 1);
        assert_eq!(page2.packages[0].plugin_id, "pkg-a");
        assert_eq!(page2.packages[0].version, "2.0.0");
        assert_eq!(page2.packages[0].id, orig_id_a);
        assert_eq!(page2.packages[0].created_at, time_a);
        assert!(page2.next_cursor.is_none());
    }

    #[tokio::test]
    async fn test_marketplace_immutable_releases_and_guild_pinning_issue_407() {
        let store = Storage::memory();
        let hash_v1 = "1111111111111111111111111111111111111111111111111111111111111111";
        let hash_v2 = "2222222222222222222222222222222222222222222222222222222222222222";
        let manifest_v1 =
            serde_json::json!({"id": "pkg-pinned", "version": "1.0.0", "title": "Version 1"});
        let manifest_v2 =
            serde_json::json!({"id": "pkg-pinned", "version": "2.0.0", "title": "Version 2"});

        // 1. Publish pkg-pinned at 1.0.0
        let pkg_v1 = PluginMarketplacePackage {
            id: Uuid::new_v4(),
            plugin_id: "pkg-pinned".to_string(),
            name: "Pinned Package".to_string(),
            version: "1.0.0".to_string(),
            author: "dev_author".to_string(),
            sha256_hash: hash_v1.to_string(),
            manifest: manifest_v1.clone(),
            is_verified: true,
            created_at: Timestamp::now(),
        };
        let published_v1 = store.publish_marketplace_package(pkg_v1).await.unwrap();
        assert_eq!(published_v1.version, "1.0.0");

        // 2. Release 1.0.0 exists and matches original payload
        let rel_v1 = store
            .get_marketplace_release("pkg-pinned", "1.0.0")
            .await
            .unwrap()
            .expect("release 1.0.0 must exist");
        assert_eq!(rel_v1.sha256_hash, hash_v1);
        assert_eq!(rel_v1.manifest, manifest_v1);
        assert!(rel_v1.is_verified);

        // 3. Guild G1 installs 1.0.0
        let inst_g1 = PluginGuildInstallation {
            id: Uuid::new_v4(),
            guild_id: "guild-1".to_string(),
            plugin_id: "pkg-pinned".to_string(),
            version: "1.0.0".to_string(),
            enabled: true,
            config: serde_json::json!({}),
            installed_at: Timestamp::now(),
        };
        let saved_g1 = store.install_plugin_package(inst_g1).await.unwrap();
        assert_eq!(saved_g1.version, "1.0.0");

        // 4. Attempting to install unknown version 9.9.9 fails
        let inst_invalid = PluginGuildInstallation {
            id: Uuid::new_v4(),
            guild_id: "guild-1".to_string(),
            plugin_id: "pkg-pinned".to_string(),
            version: "9.9.9".to_string(),
            enabled: true,
            config: serde_json::json!({}),
            installed_at: Timestamp::now(),
        };
        assert!(store.install_plugin_package(inst_invalid).await.is_err());

        // 5. Attempting to re-publish version 1.0.0 fails
        let pkg_v1_dup = PluginMarketplacePackage {
            id: Uuid::new_v4(),
            plugin_id: "pkg-pinned".to_string(),
            name: "Pinned Package".to_string(),
            version: "1.0.0".to_string(),
            author: "dev_author".to_string(),
            sha256_hash: hash_v1.to_string(),
            manifest: manifest_v1.clone(),
            is_verified: false,
            created_at: Timestamp::now(),
        };
        assert!(store.publish_marketplace_package(pkg_v1_dup).await.is_err());

        // 6. Publisher updates package to version 2.0.0
        let pkg_v2 = PluginMarketplacePackage {
            id: Uuid::new_v4(),
            plugin_id: "pkg-pinned".to_string(),
            name: "Pinned Package Updated".to_string(),
            version: "2.0.0".to_string(),
            author: "dev_author".to_string(),
            sha256_hash: hash_v2.to_string(),
            manifest: manifest_v2.clone(),
            is_verified: false,
            created_at: Timestamp::now(),
        };
        let published_v2 = store.publish_marketplace_package(pkg_v2).await.unwrap();
        assert_eq!(published_v2.version, "2.0.0");

        // 7. Guild G1's installation STILL points to 1.0.0 (no auto-upgrade)
        let installed_g1 = store.list_installed_plugins("guild-1").await.unwrap();
        assert_eq!(installed_g1.len(), 1);
        assert_eq!(installed_g1[0].plugin_id, "pkg-pinned");
        assert_eq!(installed_g1[0].version, "1.0.0");

        // 8. Release 1.0.0 is STILL present and untouched
        let rel_v1_after = store
            .get_marketplace_release("pkg-pinned", "1.0.0")
            .await
            .unwrap()
            .expect("release 1.0.0 must still exist after 2.0.0 publication");
        assert_eq!(rel_v1_after.sha256_hash, hash_v1);
        assert_eq!(rel_v1_after.manifest, manifest_v1);

        // 9. Release 2.0.0 exists
        let rel_v2 = store
            .get_marketplace_release("pkg-pinned", "2.0.0")
            .await
            .unwrap()
            .expect("release 2.0.0 must exist");
        assert_eq!(rel_v2.sha256_hash, hash_v2);
        assert_eq!(rel_v2.manifest, manifest_v2);

        // 10. Guild G2 installs 2.0.0
        let inst_g2 = PluginGuildInstallation {
            id: Uuid::new_v4(),
            guild_id: "guild-2".to_string(),
            plugin_id: "pkg-pinned".to_string(),
            version: "2.0.0".to_string(),
            enabled: true,
            config: serde_json::json!({}),
            installed_at: Timestamp::now(),
        };
        let saved_g2 = store.install_plugin_package(inst_g2).await.unwrap();
        assert_eq!(saved_g2.version, "2.0.0");

        // 11. Guild G3 can choose to install 1.0.0 even though 2.0.0 is the latest package
        let inst_g3 = PluginGuildInstallation {
            id: Uuid::new_v4(),
            guild_id: "guild-3".to_string(),
            plugin_id: "pkg-pinned".to_string(),
            version: "1.0.0".to_string(),
            enabled: true,
            config: serde_json::json!({}),
            installed_at: Timestamp::now(),
        };
        let saved_g3 = store.install_plugin_package(inst_g3).await.unwrap();
        assert_eq!(saved_g3.version, "1.0.0");

        // 12. list_marketplace_releases returns both releases
        let all_releases = store
            .list_marketplace_releases_page("pkg-pinned", 25, None)
            .await
            .unwrap()
            .unwrap()
            .releases;
        assert_eq!(all_releases.len(), 2);
        assert_eq!(all_releases[0].version, "2.0.0");
        assert_eq!(all_releases[1].version, "1.0.0");
    }
}
