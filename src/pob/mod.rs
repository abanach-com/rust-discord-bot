pub(super) mod routes;

use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::PoeGame;
use crate::datetime::Timestamp;
use crate::integrations::CredentialCrypto;
use crate::storage::validate_snowflake;

const BUILD_QUOTA: i64 = 200;
const VERSION_QUOTA: i64 = 500;
const VERSION_BYTES_QUOTA: i64 = 256 * 1024 * 1024;
const MAX_BUILD_CODE: usize = 512 * 1024;
const TITLE_MAX: usize = 120;
const SECRET_INPUT_MAX: usize = 4096;
const OAUTH_ENTITY: &str = "pob_poe_oauth_tokens";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Visibility {
    Private,
    Guild,
    Public,
}

impl Visibility {
    const fn value(self) -> &'static str {
        match self {
            Self::Private => "private",
            Self::Guild => "guild",
            Self::Public => "public",
        }
    }
}

/// Construct from current, server-authorized Discord guild membership.
#[derive(Clone, Copy)]
pub struct GuildMember<'a> {
    guild: &'a str,
    user: &'a str,
}

impl<'a> GuildMember<'a> {
    pub fn new(guild: &'a str, user: &'a str) -> Result<Self> {
        for (label, id) in [("guild_id", guild), ("user_id", user)] {
            validate_snowflake(label, id)?;
            ensure!(!id.starts_with('0'), "noncanonical Discord ID");
        }
        Ok(Self { guild, user })
    }

    pub(super) fn ids(self) -> (&'a str, &'a str) {
        (self.guild, self.user)
    }
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct Build {
    pub id: String,
    pub user_id: String,
    pub title: String,
    pub league: String,
    pub visibility: String,
    pub updated_at: Timestamp,
}

pub struct NewBuild<'a> {
    pub title: &'a str,
    pub league: &'a str,
    pub visibility: Visibility,
    pub code: &'a str,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct BuildVersion {
    pub version: i32,
    pub author_user_id: String,
    pub build_code: String,
    pub created_at: Timestamp,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct VersionSummary {
    pub version: i32,
    pub author_user_id: String,
    pub created_at: Timestamp,
}

pub struct PostgresPlanner<'a> {
    pool: &'a PgPool,
}

impl<'a> PostgresPlanner<'a> {
    pub fn new(pool: &'a PgPool) -> Self {
        Self { pool }
    }

    pub async fn list(
        &self,
        actor: GuildMember<'_>,
        game: PoeGame,
        limit: i64,
    ) -> Result<Vec<Build>> {
        ensure!((1..=100).contains(&limit), "invalid build list limit");
        Ok(sqlx::query_as(
            "SELECT legacy_id::text AS id, user_id, title, league, visibility, updated_at
             FROM pob_builds WHERE guild_id = $1 AND game = $2
               AND (user_id = $3 OR visibility IN ('guild', 'public'))
             ORDER BY updated_at DESC, legacy_id DESC LIMIT $4",
        )
        .bind(actor.guild)
        .bind(game.database_id())
        .bind(actor.user)
        .bind(limit)
        .fetch_all(self.pool)
        .await?)
    }

    pub async fn version(
        &self,
        actor: GuildMember<'_>,
        game: PoeGame,
        id: i64,
        version: Option<i32>,
    ) -> Result<Option<BuildVersion>> {
        ensure!(
            id > 0 && version.is_none_or(|value| value > 0),
            "invalid build version"
        );
        Ok(sqlx::query_as(
            "SELECT v.version, v.author_user_id, v.build_code, v.created_at
             FROM pob_builds b JOIN pob_build_versions v
               ON b.guild_id = v.guild_id AND b.legacy_id = v.build_id
             WHERE b.guild_id = $1 AND b.game = $2 AND b.legacy_id = $3
               AND (b.user_id = $4 OR b.visibility IN ('guild', 'public'))
               AND ($5::int IS NULL OR v.version = $5)
             ORDER BY v.version DESC LIMIT 1",
        )
        .bind(actor.guild)
        .bind(game.database_id())
        .bind(id)
        .bind(actor.user)
        .bind(version)
        .fetch_optional(self.pool)
        .await?)
    }

    pub async fn versions(
        &self,
        actor: GuildMember<'_>,
        game: PoeGame,
        id: i64,
        limit: i64,
    ) -> Result<Option<Vec<VersionSummary>>> {
        ensure!(
            id > 0 && (1..=100).contains(&limit),
            "invalid build ID or limit"
        );
        let rows: Vec<VersionSummary> = sqlx::query_as(
            "SELECT v.version, v.author_user_id, v.created_at
             FROM pob_builds b JOIN pob_build_versions v
               ON b.guild_id = v.guild_id AND b.legacy_id = v.build_id
             WHERE b.guild_id = $1 AND b.game = $2 AND b.legacy_id = $3
               AND (b.user_id = $4 OR b.visibility IN ('guild', 'public'))
             ORDER BY v.version DESC LIMIT $5",
        )
        .bind(actor.guild)
        .bind(game.database_id())
        .bind(id)
        .bind(actor.user)
        .bind(limit)
        .fetch_all(self.pool)
        .await?;
        Ok((!rows.is_empty()).then_some(rows))
    }

    pub async fn create(
        &self,
        actor: GuildMember<'_>,
        game: PoeGame,
        input: NewBuild<'_>,
    ) -> Result<Build> {
        let mut tx = self.pool.begin().await?;
        lock_owner(&mut tx, actor).await?;
        let build = insert_build(&mut tx, actor, game, input, serde_json::json!({})).await?;
        tx.commit().await?;
        Ok(build)
    }

    pub async fn fork(
        &self,
        actor: GuildMember<'_>,
        game: PoeGame,
        id: i64,
        title: &str,
    ) -> Result<Option<Build>> {
        ensure!(id > 0, "invalid build ID");
        let mut tx = self.pool.begin().await?;
        lock_owner(&mut tx, actor).await?;
        let source: Option<(String, i32, String)> = sqlx::query_as(
            "SELECT b.league, v.version, v.build_code
             FROM pob_builds b JOIN pob_build_versions v
               ON b.guild_id = v.guild_id AND b.legacy_id = v.build_id
             WHERE b.guild_id = $1 AND b.game = $2 AND b.legacy_id = $3
               AND (b.user_id = $4 OR b.visibility IN ('guild', 'public'))
             ORDER BY v.version DESC LIMIT 1 FOR SHARE OF b",
        )
        .bind(actor.guild)
        .bind(game.database_id())
        .bind(id)
        .bind(actor.user)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((league, source_version, code)) = source else {
            return Ok(None);
        };
        let build = insert_build(
            &mut tx,
            actor,
            game,
            NewBuild {
                title,
                league: &league,
                visibility: Visibility::Private,
                code: &code,
            },
            serde_json::json!({"fork": {"build_id": id.to_string(), "version": source_version}}),
        )
        .await?;
        tx.commit().await?;
        Ok(Some(build))
    }

    pub async fn append_version(
        &self,
        actor: GuildMember<'_>,
        game: PoeGame,
        id: i64,
        code: &str,
    ) -> Result<Option<i32>> {
        validate_code(code)?;
        let mut tx = self.pool.begin().await?;
        lock_owner(&mut tx, actor).await?;
        let owner: Option<i64> = sqlx::query_scalar(
            "SELECT legacy_id FROM pob_builds
             WHERE guild_id = $1 AND game = $2 AND legacy_id = $3 AND user_id = $4 FOR UPDATE",
        )
        .bind(actor.guild)
        .bind(game.database_id())
        .bind(id)
        .bind(actor.user)
        .fetch_optional(&mut *tx)
        .await?;
        if owner.is_none() {
            return Ok(None);
        }
        let (count, highest): (i64, Option<i32>) = sqlx::query_as(
            "SELECT COUNT(*), MAX(version) FROM pob_build_versions WHERE guild_id = $1 AND build_id = $2",
        )
        .bind(actor.guild).bind(id).fetch_one(&mut *tx).await?;
        ensure!(count < VERSION_QUOTA, "version quota reached");
        let version = highest
            .unwrap_or(0)
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("version limit reached"))?;
        check_code_quota(&mut tx, actor, code.len()).await?;
        insert_version(&mut tx, actor, id, version, code).await?;
        sqlx::query(
            "UPDATE pob_builds SET updated_at = NOW() WHERE guild_id = $1 AND legacy_id = $2",
        )
        .bind(actor.guild)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(Some(version))
    }

    pub async fn update(
        &self,
        actor: GuildMember<'_>,
        game: PoeGame,
        id: i64,
        title: &str,
        visibility: Visibility,
    ) -> Result<bool> {
        let title = validate_label(title, TITLE_MAX)?;
        Ok(sqlx::query(
            "UPDATE pob_builds SET title = $5, visibility = $6, updated_at = NOW()
             WHERE guild_id = $1 AND game = $2 AND legacy_id = $3 AND user_id = $4",
        )
        .bind(actor.guild)
        .bind(game.database_id())
        .bind(id)
        .bind(actor.user)
        .bind(title)
        .bind(visibility.value())
        .execute(self.pool)
        .await?
        .rows_affected()
            != 0)
    }

    pub async fn delete(&self, actor: GuildMember<'_>, game: PoeGame, id: i64) -> Result<bool> {
        Ok(sqlx::query(
            "DELETE FROM pob_builds WHERE guild_id = $1 AND game = $2 AND legacy_id = $3 AND user_id = $4",
        )
        .bind(actor.guild).bind(game.database_id()).bind(id).bind(actor.user)
        .execute(self.pool).await?.rows_affected() != 0)
    }
}

async fn lock_owner(tx: &mut Transaction<'_, Postgres>, actor: GuildMember<'_>) -> Result<()> {
    // All version and build writes for the same owner share this lock across processes.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("pob:builds:{}:{}", actor.guild, actor.user))
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn check_code_quota(
    tx: &mut Transaction<'_, Postgres>,
    actor: GuildMember<'_>,
    additional_bytes: usize,
) -> Result<()> {
    let used: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(octet_length(v.build_code)), 0)
         FROM pob_build_versions v JOIN pob_builds b
           ON b.guild_id = v.guild_id AND b.legacy_id = v.build_id
         WHERE b.guild_id = $1 AND b.user_id = $2",
    )
    .bind(actor.guild)
    .bind(actor.user)
    .fetch_one(&mut **tx)
    .await?;
    ensure!(
        used <= VERSION_BYTES_QUOTA - additional_bytes as i64,
        "saved build code byte quota reached"
    );
    Ok(())
}

async fn insert_build(
    tx: &mut Transaction<'_, Postgres>,
    actor: GuildMember<'_>,
    game: PoeGame,
    input: NewBuild<'_>,
    settings: serde_json::Value,
) -> Result<Build> {
    validate_code(input.code)?;
    let title = validate_label(input.title, TITLE_MAX)?;
    let league = validate_label(input.league, 120)?;
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM pob_builds WHERE guild_id = $1 AND user_id = $2")
            .bind(actor.guild)
            .bind(actor.user)
            .fetch_one(&mut **tx)
            .await?;
    ensure!(count < BUILD_QUOTA, "build quota reached");
    check_code_quota(tx, actor, input.code.len()).await?;

    // Imported IDs share this namespace. The unique constraint also guards the generated ID.
    let id = (Uuid::new_v4().as_u128() % (i64::MAX as u128)) as i64 + 1;
    let build = sqlx::query_as(
        "INSERT INTO pob_builds (guild_id, user_id, game, league, legacy_id, title, visibility, settings)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         RETURNING legacy_id::text AS id, user_id, title, league, visibility, updated_at",
    )
    .bind(actor.guild).bind(actor.user).bind(game.database_id()).bind(league)
    .bind(id).bind(title).bind(input.visibility.value()).bind(settings).fetch_one(&mut **tx).await?;
    insert_version(tx, actor, id, 1, input.code).await?;
    Ok(build)
}

async fn insert_version(
    tx: &mut Transaction<'_, Postgres>,
    actor: GuildMember<'_>,
    id: i64,
    version: i32,
    code: &str,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO pob_build_versions (guild_id, build_id, version, author_user_id, build_code)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(actor.guild)
    .bind(id)
    .bind(version)
    .bind(actor.user)
    .bind(code)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

fn validate_code(code: &str) -> Result<()> {
    let payload = code.trim_end_matches('=');
    ensure!(
        !payload.is_empty()
            && code.len() <= MAX_BUILD_CODE
            && payload.len() % 4 != 1
            && payload
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
            && (payload.len() == code.len()
                || (code.len().is_multiple_of(4) && code.len() - payload.len() <= 2)),
        "invalid Path of Building share code"
    );
    Ok(())
}

fn validate_label(label: &str, limit: usize) -> Result<&str> {
    let label = label.trim();
    ensure!(
        !label.is_empty() && label.len() <= limit && !label.chars().any(char::is_control),
        "invalid build label"
    );
    Ok(label)
}

pub struct OAuthCredentials {
    pub access: String,
    pub refresh: Option<String>,
    pub expires_at: Option<Timestamp>,
}

impl PostgresPlanner<'_> {
    pub async fn store_oauth_credentials(
        &self,
        actor: GuildMember<'_>,
        crypto: &CredentialCrypto,
        credentials: &OAuthCredentials,
    ) -> Result<()> {
        let (access, refresh) = encrypt_credentials(actor, crypto, credentials)?;
        sqlx::query(
            "INSERT INTO pob_poe_oauth_tokens (guild_id, user_id, access_token, refresh_token, expires_at)
             VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT (guild_id, user_id) DO UPDATE SET
               access_token = EXCLUDED.access_token, refresh_token = EXCLUDED.refresh_token,
               expires_at = EXCLUDED.expires_at, updated_at = NOW()",
        )
        .bind(actor.guild).bind(actor.user).bind(access).bind(refresh).bind(credentials.expires_at)
        .execute(self.pool).await?;
        Ok(())
    }

    pub async fn load_oauth_credentials(
        &self,
        actor: GuildMember<'_>,
        crypto: &CredentialCrypto,
    ) -> Result<Option<OAuthCredentials>> {
        let row: Option<(String, Option<String>, Option<Timestamp>)> = sqlx::query_as(
            "SELECT access_token, refresh_token, expires_at FROM pob_poe_oauth_tokens
             WHERE guild_id = $1 AND user_id = $2",
        )
        .bind(actor.guild)
        .bind(actor.user)
        .fetch_optional(self.pool)
        .await?;
        row.map(|(access, refresh, expires_at)| {
            decrypt_credentials(actor, crypto, &access, refresh.as_deref(), expires_at)
        })
        .transpose()
    }

    pub async fn unlink_oauth(&self, actor: GuildMember<'_>) -> Result<bool> {
        Ok(
            sqlx::query("DELETE FROM pob_poe_oauth_tokens WHERE guild_id = $1 AND user_id = $2")
                .bind(actor.guild)
                .bind(actor.user)
                .execute(self.pool)
                .await?
                .rows_affected()
                != 0,
        )
    }
}

fn encrypt_credentials(
    actor: GuildMember<'_>,
    crypto: &CredentialCrypto,
    credentials: &OAuthCredentials,
) -> Result<(String, Option<String>)> {
    let encrypt = |field, value: &str| {
        ensure!(
            !value.is_empty()
                && value.len() <= SECRET_INPUT_MAX
                && value.bytes().all(|byte| byte.is_ascii_graphic()),
            "invalid OAuth credential"
        );
        crypto.encrypt_field(actor.guild, OAUTH_ENTITY, actor.user, field, value)
    };
    Ok((
        encrypt("access_token", &credentials.access)?,
        credentials
            .refresh
            .as_deref()
            .map(|value| encrypt("refresh_token", value))
            .transpose()?,
    ))
}

fn decrypt_credentials(
    actor: GuildMember<'_>,
    crypto: &CredentialCrypto,
    access: &str,
    refresh: Option<&str>,
    expires_at: Option<Timestamp>,
) -> Result<OAuthCredentials> {
    let decrypt = |field, value: &str| {
        ensure!(
            CredentialCrypto::is_encrypted(value) && value.len() <= SECRET_INPUT_MAX * 2 + 128,
            "invalid encrypted OAuth credential"
        );
        crypto.decrypt_field(actor.guild, OAUTH_ENTITY, actor.user, field, value)
    };
    Ok(OAuthCredentials {
        access: decrypt("access_token", access)?,
        refresh: refresh
            .map(|value| decrypt("refresh_token", value))
            .transpose()?,
        expires_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credentials_are_authenticated_per_guild_user_and_field() {
        let crypto = CredentialCrypto::generate_ephemeral();
        let actor = GuildMember::new("41", "71").unwrap();
        let other_user = GuildMember::new("41", "72").unwrap();
        let other_guild = GuildMember::new("42", "71").unwrap();
        let input = OAuthCredentials {
            access: "synthetic-access".into(),
            refresh: Some("synthetic-refresh".into()),
            expires_at: None,
        };
        let (access, refresh) = encrypt_credentials(actor, &crypto, &input).unwrap();
        let refresh = refresh.unwrap();
        assert!(CredentialCrypto::is_encrypted(&access));
        assert!(!access.contains(&input.access));
        assert_eq!(
            decrypt_credentials(actor, &crypto, &access, Some(&refresh), None)
                .unwrap()
                .access,
            input.access
        );
        assert!(decrypt_credentials(actor, &crypto, &refresh, Some(&access), None).is_err());
        assert!(decrypt_credentials(other_user, &crypto, &access, None, None).is_err());
        assert!(decrypt_credentials(other_guild, &crypto, &access, None, None).is_err());
        assert!(decrypt_credentials(actor, &crypto, &input.access, None, None).is_err());
    }

    #[tokio::test]
    #[ignore = "requires the isolated m04_fixture database with M-03 migrations 0074 and 0075"]
    async fn planner_and_reference_paths_use_the_m03_schema() {
        use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
        let options: PgConnectOptions = std::env::var("M04_TEST_DATABASE_URL")
            .expect("local m04_fixture URL")
            .parse()
            .unwrap();
        assert_eq!(options.get_host(), "127.0.0.1");
        assert_eq!(options.get_database(), Some("m04_fixture"));

        let pool = PgPoolOptions::new()
            .max_connections(4)
            .connect_with(options)
            .await
            .unwrap();
        let planner = PostgresPlanner::new(&pool);
        let owner = GuildMember::new("41", "71").unwrap();
        let reader = GuildMember::new("41", "72").unwrap();
        let other_guild = GuildMember::new("42", "71").unwrap();
        let game = PoeGame::Poe2;
        let build = planner
            .create(
                owner,
                game,
                NewBuild {
                    title: "Synthetic build",
                    league: "Fixture league",
                    visibility: Visibility::Private,
                    code: "eJzSyntheticCode",
                },
            )
            .await
            .unwrap();
        let id = build.id.parse().unwrap();
        assert_eq!(planner.list(owner, game, 10).await.unwrap()[0].id, build.id);
        assert!(planner.list(reader, game, 10).await.unwrap().is_empty());
        assert!(
            planner
                .list(owner, PoeGame::Poe1, 10)
                .await
                .unwrap()
                .is_empty()
        );
        assert!(
            planner
                .version(other_guild, game, id, None)
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            planner
                .version(reader, game, id, None)
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            planner
                .append_version(reader, game, id, "eJzFixture")
                .await
                .unwrap()
                .is_none()
        );

        assert!(
            planner
                .fork(reader, game, id, "Hidden fork")
                .await
                .unwrap()
                .is_none()
        );

        let (one, two) = tokio::join!(
            planner.append_version(owner, game, id, "eJzFixtureA"),
            planner.append_version(owner, game, id, "eJzFixtureB"),
        );
        let mut versions = [one.unwrap().unwrap(), two.unwrap().unwrap()];
        versions.sort();
        assert_eq!(versions, [2, 3]);
        assert!(
            planner
                .update(owner, game, id, "Revised build", Visibility::Guild)
                .await
                .unwrap()
        );
        assert_eq!(
            planner
                .version(reader, game, id, None)
                .await
                .unwrap()
                .unwrap()
                .version,
            3
        );
        assert!(
            planner
                .version(reader, PoeGame::Poe1, id, None)
                .await
                .unwrap()
                .is_none()
        );

        let fork = planner
            .fork(reader, game, id, "Guild copy")
            .await
            .unwrap()
            .unwrap();
        let fork_id = fork.id.parse().unwrap();
        assert_eq!(fork.visibility, "private");
        assert!(
            planner
                .version(owner, game, fork_id, None)
                .await
                .unwrap()
                .is_none()
        );
        let cloned = planner
            .version(reader, game, fork_id, None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(cloned.version, 1);
        assert!(matches!(
            cloned.build_code.as_str(),
            "eJzFixtureA" | "eJzFixtureB"
        ));
        assert!(planner.delete(reader, game, fork_id).await.unwrap());
        assert!(!planner.delete(reader, game, id).await.unwrap());
        assert!(planner.delete(owner, game, id).await.unwrap());

        let crypto = CredentialCrypto::generate_ephemeral();
        let credentials = OAuthCredentials {
            access: "synthetic-access".into(),
            refresh: None,
            expires_at: None,
        };
        planner
            .store_oauth_credentials(owner, &crypto, &credentials)
            .await
            .unwrap();
        assert!(
            planner
                .load_oauth_credentials(reader, &crypto)
                .await
                .unwrap()
                .is_none()
        );
        let access = planner
            .load_oauth_credentials(owner, &crypto)
            .await
            .unwrap()
            .unwrap()
            .access;
        assert!(access == credentials.access);
        assert!(planner.unlink_oauth(owner).await.unwrap());

        use crate::integrations::providers::gaming_hub::poe2::{Reference, reference_page};
        sqlx::query("INSERT INTO poe2_trade_stats (legacy_id, stat_key, label) VALUES (10, 'fixture.stat', 'Synthetic stat')")
            .execute(&pool).await.unwrap();
        let stats = reference_page(&pool, Reference::TradeStats, 0, 10)
            .await
            .unwrap();
        assert_eq!(stats[0]["stat_key"], "fixture.stat");
        sqlx::query(
            "DELETE FROM poe2_trade_stats WHERE legacy_id = 10 AND stat_key = 'fixture.stat'",
        )
        .execute(&pool)
        .await
        .unwrap();
    }
}
