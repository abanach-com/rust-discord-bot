use anyhow::{Context, Result, ensure};
use serde_json::Value;
use sqlx::{Row, mysql::MySqlRow};

use super::{Dataset, Kind::*, Record};

const POE_ACCOUNT_PREFIX: &str = "https://www.pathofexile.com/account/view-profile/";
const POE_NINJA_PREFIX: &str = "https://poe.ninja/profile/";

pub(super) const DATASET: Dataset = Dataset {
    source: "member_links",
    target: "linked_accounts",
    query: r#"SELECT CAST(g.guild_id AS CHAR) AS guild_id,
                     CAST(l.user_id AS CHAR) AS discord_user_id,
                     l.provider, l.external_id AS provider_subject, l.url AS source_url,
                     CAST(l.verified AS CHAR) AS source_verified,
                     CAST(COUNT(*) OVER (PARTITION BY l.guild_id, BINARY l.provider, BINARY l.url) AS CHAR)
                         AS source_profile_claims,
                     '{"self_reported":true,"verified":false,"noctis_member_link":true}' AS attributes,
                     CAST(l.updated_at AS CHAR) AS verified_at, NULL AS synced_role_id
              FROM member_links l LEFT JOIN guilds g ON g.guild_id = l.guild_id
              ORDER BY l.guild_id, l.user_id, l.provider LIMIT ? OFFSET ?"#,
    keys: &["guild_id", "discord_user_id", "provider"],
    fields: &[
        ("guild_id", Snowflake),
        ("discord_user_id", Snowflake),
        ("provider", Text),
        ("provider_subject", Text),
        ("attributes", JsonObject),
        // Self-reported profiles use this required column for the profile write
        // timestamp. The attributes and role, not the timestamp, establish trust.
        ("verified_at", Timestamp),
        ("synced_role_id", OptionalSnowflake),
    ],
};

pub(super) fn project(row: &MySqlRow, record: &mut Record) -> Result<()> {
    let read = |field| {
        row.try_get::<String, _>(field)
            .map_err(|_| anyhow::anyhow!("could not read member profile metadata"))
    };
    ensure!(
        read("source_verified")? == "0",
        "member link needs verification evidence or has an invalid verification flag"
    );
    let subject = profile_subject(
        record["provider"]
            .as_str()
            .context("missing profile provider")?,
        record["provider_subject"]
            .as_str()
            .context("missing profile identity")?,
        &read("source_url")?,
    )?;
    ensure!(
        read("source_profile_claims")? == "1",
        "source member profile is attributed to multiple users in one guild"
    );
    record.insert("provider_subject".into(), Value::String(subject));
    Ok(())
}

fn profile_subject(provider: &str, external_id: &str, url: &str) -> Result<String> {
    match provider {
        "poe_account" => {
            ensure!(
                account_segment(external_id, 64)
                    && url == format!("{POE_ACCOUNT_PREFIX}{}", external_id.replace('#', "%23")),
                "Path of Exile account ID and canonical profile URL do not match"
            );
            Ok(external_id.to_owned())
        }
        "poe_ninja" => {
            let segment = url
                .strip_prefix(POE_NINJA_PREFIX)
                .context("unsupported poe.ninja profile URL")?;
            let account = segment.replace("%23", "#");
            ensure!(
                url.len() <= 400
                    && account_segment(&account, 191)
                    && segment == account.replace('#', "%23")
                    && (external_id == account || external_id == url),
                "poe.ninja identity needs a matching canonical profile URL"
            );
            Ok(url.to_owned())
        }
        _ => anyhow::bail!("unsupported member link provider"),
    }
}

// The runtime accepts broader inputs. Only the canonical single-segment forms
// whose ID and URL can be compared exactly are supported for legacy replay.
fn account_segment(value: &str, limit: usize) -> bool {
    !value.is_empty()
        && value.len() <= limit
        && !matches!(value, "." | "..")
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'#'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_profiles_require_agreeing_source_ids() {
        let account_url = "https://www.pathofexile.com/account/view-profile/Example%231234";
        assert_eq!(
            profile_subject("poe_account", "Example#1234", account_url).unwrap(),
            "Example#1234"
        );
        let ninja_url = "https://poe.ninja/profile/Example-1234";
        for id in ["Example-1234", ninja_url] {
            assert_eq!(
                profile_subject("poe_ninja", id, ninja_url).unwrap(),
                ninja_url
            );
        }
        for (provider, id, url) in [
            ("poe_account", "Unrelated", account_url),
            (
                "poe_account",
                "..",
                "https://www.pathofexile.com/account/view-profile/..",
            ),
            (
                "poe_ninja",
                "Example-1234",
                "https://poe.ninja.example.invalid/profile/Example-1234",
            ),
            (
                "poe_ninja",
                "Example-1234",
                "https://poe.ninja/profile/Example-1234?private=value",
            ),
            (
                "poe_ninja",
                "Example-1234",
                "https://poe.ninja/profile/Example-1234/alternate",
            ),
            ("unknown", "Example-1234", ninja_url),
        ] {
            assert!(profile_subject(provider, id, url).is_err());
        }
    }
}
