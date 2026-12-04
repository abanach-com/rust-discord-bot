mod archive_media;
mod datasets;
mod network_replay;

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::process::ExitCode;

use anyhow::{Context, Result, bail, ensure};
use rustybot_credential_crypto::CredentialCrypto;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{
    AssertSqlSafe, ConnectOptions, Connection, Executor, MySqlConnection, PgConnection, SqlSafeStr,
    mysql::MySqlConnectOptions, postgres::PgConnectOptions,
};
use uuid::Uuid;

use datasets::{DEFERRED_SOURCES, Dataset, PROGRESSION_INPUTS, Record, mappings};

const BATCH_SIZE: i64 = 1_000;
const SOURCE_COVERAGE: &str = include_str!("../source-coverage.csv");

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    DryRun,
    Verify,
    Apply,
}

impl Mode {
    fn parse() -> Result<Option<Self>> {
        let args = env::args_os().skip(1).collect::<Vec<_>>();
        let [arg] = args.as_slice() else {
            bail!("pass one of --dry-run, --verify or --apply");
        };
        match arg.to_str() {
            Some("--dry-run") => Ok(Some(Self::DryRun)),
            Some("--verify") => Ok(Some(Self::Verify)),
            Some("--apply") => Ok(Some(Self::Apply)),
            Some("--help" | "-h") => Ok(None),
            _ => bail!("pass one of --dry-run, --verify or --apply"),
        }
    }

    fn result_label(self) -> &'static str {
        match self {
            Self::DryRun => "validated",
            Self::Verify => "verified",
            Self::Apply => "imported and verified",
        }
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let result = match Mode::parse() {
        Ok(Some(mode)) => run(mode).await,
        Ok(None) => {
            println!("Usage: noctis-migrator (--dry-run | --verify | --apply)");
            Ok(())
        }
        Err(error) => Err(error),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Noctis ETL failed: {error:#}");
            ExitCode::FAILURE
        }
    }
}

async fn run(mode: Mode) -> Result<()> {
    let source_options = env_option("SOURCE_MYSQL_URL")?
        .parse::<MySqlConnectOptions>()
        .map_err(|_| anyhow::anyhow!("invalid SOURCE_MYSQL_URL"))?
        .disable_statement_logging();
    let target_options = env_option("TARGET_DATABASE_URL")?
        .parse::<PgConnectOptions>()
        .map_err(|_| anyhow::anyhow!("invalid TARGET_DATABASE_URL"))?
        .disable_statement_logging();
    let credential_key = env_option("INTEGRATION_CREDENTIAL_KEY")?;
    let key_id =
        env::var("INTEGRATION_CREDENTIAL_ACTIVE_KEY_ID").unwrap_or_else(|_| "v1".to_owned());
    let crypto = CredentialCrypto::from_hex_key(key_id, &credential_key)
        .map_err(|_| anyhow::anyhow!("invalid integration credential key configuration"))?;

    let mut source = source_options
        .connect()
        .await
        .map_err(|_| anyhow::anyhow!("MariaDB connection failed"))?;
    setup_source(&mut source).await?;
    let has_deferred = inspect_deferred_sources(&mut source).await?;
    let incomplete_catalog = inspect_source_coverage(&mut source).await?;
    ensure!(
        mode == Mode::DryRun || !(has_deferred || incomplete_catalog),
        "source contains deferred rows or an unverified catalog; run --dry-run to review the import limits"
    );

    let mut target = target_options
        .connect()
        .await
        .map_err(|_| anyhow::anyhow!("PostgreSQL connection failed"))?;
    let mut tx = target
        .begin()
        .await
        .map_err(|_| anyhow::anyhow!("PostgreSQL transaction failed"))?;
    setup_target(&mut tx, mode).await?;
    if mode == Mode::Apply {
        // The page and its scoped revision history reference each other.
        sqlx::query(
            "SET CONSTRAINTS public.knowledge_pages_draft_revision_fk,
             public.knowledge_pages_source_draft_fk, public.knowledge_pages_source_publication_fk DEFERRED",
        )
        .execute(&mut *tx)
        .await
        .map_err(|_| anyhow::anyhow!("could not defer Wiki revision references"))?;
    }

    let media = archive_media::MediaInput::from_env()?;
    let mut media_results = archive_media::MediaResults::default();
    let mut results = Vec::new();
    let mut written = 0;
    for dataset in mappings() {
        let (rows, changed) = process_dataset(&mut source, &mut tx, dataset, mode, &crypto)
            .await
            .with_context(|| format!("{} -> {}", dataset.source, dataset.target))?;
        if dataset.target == "archived_attachments" {
            media_results =
                archive_media::sync(&mut source, &mut tx, dataset, mode, media.as_ref())
                    .await
                    .context("archived attachment payloads")?;
        }
        results.push((dataset.target, rows));
        written += changed;
    }

    written += network_replay::sync(&mut tx, mode).await?;
    if mode == Mode::Apply {
        sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
            .execute(&mut *tx)
            .await
            .map_err(|_| anyhow::anyhow!("import contains an invalid deferred reference"))?;
    }

    if mode != Mode::DryRun {
        let roles_match: bool = sqlx::query_scalar(
            "SELECT NOT EXISTS (
                 SELECT 1 FROM public.guild_roster_members AS m
                 WHERE m.role_ids IS DISTINCT FROM ARRAY(
                     SELECT r.role_id FROM public.guild_roster_member_roles AS r
                     WHERE r.guild_id = m.guild_id AND r.user_id = m.user_id
                     ORDER BY length(r.role_id), r.role_id COLLATE \"C\"
                 )
             )",
        )
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| anyhow::anyhow!("could not compare roster role projections"))?;
        ensure!(roles_match, "roster role projections do not match");
    }

    if mode != Mode::DryRun {
        let heads_match: bool = sqlx::query_scalar(
            "SELECT NOT EXISTS (
                 SELECT 1 FROM public.noctis_global_pob_builds b
                 LEFT JOIN public.noctis_global_pob_versions v
                   ON v.build_id = b.legacy_id AND v.legacy_id = b.current_version_id
                 WHERE (b.current_version_id IS NOT NULL AND v.build_code IS DISTINCT FROM b.build_code)
                    OR b.version_count <> (
                       SELECT COUNT(*) FROM public.noctis_global_pob_versions h WHERE h.build_id = b.legacy_id
                    )
                    OR (b.version_count > 0) <> (b.current_version_id IS NOT NULL)
             )",
        )
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| anyhow::anyhow!("could not compare global PoB heads"))?;
        ensure!(
            heads_match,
            "global PoB head, artifact or version count does not match"
        );
    }

    if mode == Mode::Apply {
        let run_id = Uuid::new_v4();
        for &(name, count) in &results {
            sqlx::query(
                "INSERT INTO public.noctis_etl_runs (id, dataset, verified_rows) VALUES ($1, $2, $3)",
            )
            .bind(run_id)
            .bind(name)
            .bind(count)
            .execute(&mut *tx)
            .await
            .map_err(|_| anyhow::anyhow!("could not record verified import"))?;
        }
    }

    // A read-only source snapshot needs no commit. Release it before publishing.
    source
        .close()
        .await
        .map_err(|_| anyhow::anyhow!("could not close source snapshot"))?;
    tx.commit()
        .await
        .map_err(|_| anyhow::anyhow!("PostgreSQL commit failed"))?;
    for (name, count) in results {
        println!("{name}: {count} rows {}", mode.result_label());
    }
    println!(
        "archive payloads: {} verified, {} differ from Discord's declared length, {} updated",
        media_results.verified, media_results.declared_size_differences, media_results.updated
    );
    if mode == Mode::Apply {
        println!("{written} destination rows written (excluding the run audit)");
    }
    Ok(())
}

fn env_option(name: &str) -> Result<String> {
    env::var(name).map_err(|_| anyhow::anyhow!("{name} must be set"))
}

async fn setup_source(source: &mut MySqlConnection) -> Result<()> {
    for statement in [
        "SET time_zone = '+00:00'",
        "SET SESSION TRANSACTION ISOLATION LEVEL REPEATABLE READ",
        "START TRANSACTION WITH CONSISTENT SNAPSHOT, READ ONLY",
        "SET @noctis_replay_as_of = UTC_TIMESTAMP(6)",
    ] {
        sqlx::query(statement)
            .execute(&mut *source)
            .await
            .map_err(|_| anyhow::anyhow!("could not start a UTC read-only MariaDB snapshot"))?;
    }
    Ok(())
}

async fn inspect_deferred_sources(source: &mut MySqlConnection) -> Result<bool> {
    let mut has_deferred = false;
    for dataset in DEFERRED_SOURCES {
        // MariaDB can hide an existing table from this account's metadata.
        let Some(engine) = source_engine(source, dataset.table).await? else {
            bail!("{}: source table visibility is unverifiable", dataset.table);
        };
        ensure!(
            engine == "InnoDB",
            "{}: source table must use InnoDB",
            dataset.table
        );
        let count: i64 = sqlx::query_scalar(dataset.count)
            .fetch_one(&mut *source)
            .await
            .map_err(|_| {
                anyhow::anyhow!("{}: deferred row count is unverifiable", dataset.table)
            })?;
        if count > 0 {
            println!(
                "{}: {count} rows deferred ({})",
                dataset.table, dataset.reason
            );
            has_deferred = true;
        }
    }
    Ok(has_deferred)
}

async fn inspect_source_coverage(source: &mut MySqlConnection) -> Result<bool> {
    let mut actual: BTreeMap<String, String> = sqlx::query_as::<_, (String, String)>(
        "SELECT TABLE_NAME, COALESCE(ENGINE, '') FROM information_schema.TABLES
         WHERE TABLE_SCHEMA = DATABASE() AND TABLE_TYPE = 'BASE TABLE'",
    )
    .fetch_all(&mut *source)
    .await
    .map_err(|_| anyhow::anyhow!("source catalog is unverifiable"))?
    .into_iter()
    .collect();
    let mapped: BTreeSet<_> = mappings()
        .map(|dataset| dataset.source)
        .chain(PROGRESSION_INPUTS.iter().copied())
        .collect();
    let mut gap = false;
    for line in SOURCE_COVERAGE.lines().skip(1) {
        let mut fields = line.splitn(3, ',');
        let table = fields
            .next()
            .context("missing table in coverage inventory")?;
        let status = fields
            .next()
            .context("missing status in coverage inventory")?;
        ensure!(
            !table.is_empty()
                && table
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_'),
            "invalid table in coverage inventory"
        );
        ensure!(
            mapped.contains(table) == (status == "import"),
            "{table}: source coverage does not match the import mapping"
        );
        let Some(engine) = actual.remove(table) else {
            println!("{table}: expected source table is missing or not visible");
            gap = true;
            continue;
        };
        match status {
            // These have their own mapping, are explicitly excluded, or are counted
            // with a filter that removes terminal history.
            "import" => ensure!(engine == "InnoDB", "{table}: source table must use InnoDB"),
            "excluded" | "filtered" => {}
            "deferred" if table == "pob_poe_oauth_tokens" => {}
            "deferred" => {
                ensure!(engine == "InnoDB", "{table}: source table must use InnoDB");
                let query = format!("SELECT EXISTS (SELECT 1 FROM `{table}`)");
                let occupied: bool = sqlx::query_scalar(AssertSqlSafe(query))
                    .fetch_one(&mut *source)
                    .await
                    .map_err(|_| anyhow::anyhow!("{table}: source rows are unverifiable"))?;
                if occupied {
                    println!("{table}: deferred table contains rows");
                    gap = true;
                }
            }
            _ => bail!("{table}: invalid status in coverage inventory"),
        }
    }
    if !actual.is_empty() {
        println!("{} unreviewed source tables", actual.len());
        gap = true;
    }
    Ok(gap)
}

async fn source_engine(source: &mut MySqlConnection, table: &str) -> Result<Option<String>> {
    sqlx::query_scalar(
        "SELECT COALESCE(ENGINE, '') FROM information_schema.TABLES
         WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = ?",
    )
    .bind(table)
    .fetch_optional(source)
    .await
    .map_err(|_| anyhow::anyhow!("{table}: source table metadata is unverifiable"))
}

async fn setup_target(target: &mut PgConnection, mode: Mode) -> Result<()> {
    if mode == Mode::Apply {
        sqlx::query(
            "SELECT pg_advisory_xact_lock(hashtextextended('rusty-discord-bot.noctis-etl', 0))",
        )
        .execute(&mut *target)
        .await
        .map_err(|_| anyhow::anyhow!("could not acquire ETL transaction lock"))?;
    } else {
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *target)
            .await
            .map_err(|_| anyhow::anyhow!("could not start read-only PostgreSQL snapshot"))?;
    }
    sqlx::query("SET LOCAL TIME ZONE 'UTC'")
        .execute(&mut *target)
        .await
        .map_err(|_| anyhow::anyhow!("could not set PostgreSQL session timezone"))?;
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM public._sqlx_migrations
         WHERE (version BETWEEN 70 AND 83 OR version BETWEEN 85 AND 86 OR version IN (96, 97, 111)) AND success",
    )
    .fetch_one(&mut *target)
    .await
    .map_err(|_| anyhow::anyhow!("could not read PostgreSQL migration history"))?;
    ensure!(
        count == 19,
        "apply SQLx migrations 0070 through 0083, 0085 through 0086, 0096, 0097 and 0111 before running ETL"
    );
    if mode == Mode::Apply {
        let sealed: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM public.noctis_etl_seal)
             OR EXISTS (SELECT 1 FROM public.noctis_recurring_runtime)",
        )
        .fetch_one(&mut *target)
        .await
        .map_err(|_| anyhow::anyhow!("could not check the ETL seal"))?;
        ensure!(
            !sealed,
            "Noctis import is sealed after activation or authenticated erasure"
        );
    }
    Ok(())
}

async fn process_dataset(
    source: &mut MySqlConnection,
    target: &mut PgConnection,
    dataset: Dataset,
    mode: Mode,
    crypto: &CredentialCrypto,
) -> Result<(i64, u64)> {
    let select = dataset.select_sql();
    let upsert = dataset.upsert_sql();
    for statement in [&select, &upsert] {
        (&mut *target)
            .prepare(AssertSqlSafe(statement.as_str()).into_sql_str())
            .await
            .map_err(|_| {
                anyhow::anyhow!("target schema or conflict key does not match the ETL mapping")
            })?;
    }
    let engine = source_engine(source, dataset.source).await?;
    ensure!(
        engine.as_deref() == Some("InnoDB"),
        "source table must use InnoDB"
    );

    let mut seen = 0;
    let mut written = 0;
    let mut previous_key = None;
    let mut recurring_kinds = BTreeSet::new();
    let mut archive_evidence = [0; 4];
    let mut source_hash = Sha256::new();
    let mut target_hash = Sha256::new();
    loop {
        let source_rows = sqlx::query(dataset.query)
            .bind(BATCH_SIZE)
            .bind(seen)
            .fetch_all(&mut *source)
            .await
            .map_err(|_| anyhow::anyhow!("could not read a source batch"))?;
        if source_rows.is_empty() {
            break;
        }
        let mut batch = Vec::with_capacity(source_rows.len());
        for source_row in &source_rows {
            let row = dataset.decode_source(source_row)?;
            if dataset.source == "scheduled_tasks" {
                let kind = row["job_kind"].as_str().context("missing schedule kind")?;
                ensure!(
                    recurring_kinds.insert(kind.to_owned()),
                    "duplicate recurring job kind"
                );
            }
            if dataset.target == "archived_messages" {
                let status = row["reply_import_status"]
                    .as_str()
                    .context("missing archive reply status")?;
                let embeds = row["had_unverified_embeds"]
                    .as_bool()
                    .context("missing archive embed status")?;
                archive_evidence[0] += u64::from(status != "none" || embeds);
                archive_evidence[1] += u64::from(status == "verified_at_import" && !embeds);
                archive_evidence[2] += u64::from(status == "unresolved");
                archive_evidence[3] += u64::from(embeds);
            }
            let key = dataset.key(&row)?;
            ensure!(previous_key.as_ref() != Some(&key), "duplicate source key");
            previous_key = Some(key);
            hash_record(&mut source_hash, &row)?;
            batch.push(row);
        }
        seen += source_rows.len() as i64;

        if mode == Mode::DryRun {
            // Validate credential serialization and AAD without persisting an envelope.
            for row in batch {
                dataset.encrypt(row, crypto)?;
            }
            continue;
        }

        let keys = Value::Array(
            batch
                .iter()
                .map(|row| Value::Object(dataset.key_record(row)))
                .collect(),
        );
        let mut target_rows = load_target(target, dataset, &select, &keys, crypto).await?;
        if mode == Mode::Apply {
            let mut changed = Vec::new();
            for expected in &batch {
                if target_rows.get(&key_bytes(dataset, expected)?) != Some(expected) {
                    changed.push(Value::Object(dataset.encrypt(expected.clone(), crypto)?));
                }
            }
            if !changed.is_empty() {
                let result = sqlx::query(AssertSqlSafe(upsert.as_str()))
                    .bind(Value::Array(changed))
                    .execute(&mut *target)
                    .await
                    .map_err(|_| anyhow::anyhow!("target batch upsert failed"))?;
                written += result.rows_affected();
                target_rows = load_target(target, dataset, &select, &keys, crypto).await?;
            }
        }
        ensure!(target_rows.len() == batch.len(), "batch row count mismatch");
        for expected in &batch {
            let actual = target_rows
                .get(&key_bytes(dataset, expected)?)
                .context("target row missing")?;
            hash_record(&mut target_hash, actual)?;
        }
    }

    if mode != Mode::DryRun {
        let count = format!("SELECT count(*) FROM public.{}", dataset.target);
        let target_count: i64 = sqlx::query_scalar(AssertSqlSafe(count))
            .fetch_one(&mut *target)
            .await
            .map_err(|_| anyhow::anyhow!("could not count target rows"))?;
        ensure!(seen == target_count, "table row count mismatch");
        ensure!(
            source_hash.finalize() == target_hash.finalize(),
            "table checksum mismatch"
        );
    }
    if dataset.target == "archived_messages" {
        let [non_plain, verified, unresolved, embeds] = archive_evidence;
        println!(
            "guild archive: {non_plain} messages with replies or embeds, {verified} fully represented, \
             {unresolved} unresolved replies, {embeds} unverified embeds"
        );
    }
    Ok((seen, written))
}

async fn load_target(
    target: &mut PgConnection,
    dataset: Dataset,
    query: &str,
    keys: &Value,
    crypto: &CredentialCrypto,
) -> Result<BTreeMap<Vec<u8>, Record>> {
    let rows: Vec<Value> = sqlx::query_scalar(AssertSqlSafe(query))
        .bind(keys)
        .fetch_all(target)
        .await
        .map_err(|_| anyhow::anyhow!("could not read target batch"))?;
    let mut records = BTreeMap::new();
    for row in rows {
        let Value::Object(row) = row else {
            bail!("invalid target projection")
        };
        let row = dataset.decode_target(row, crypto)?;
        let key = key_bytes(dataset, &row)?;
        ensure!(records.insert(key, row).is_none(), "duplicate target key");
    }
    Ok(records)
}

fn key_bytes(dataset: Dataset, row: &Record) -> Result<Vec<u8>> {
    serde_json::to_vec(&dataset.key(row)?).map_err(|_| anyhow::anyhow!("could not encode row key"))
}

fn hash_record(hash: &mut Sha256, row: &Record) -> Result<()> {
    let record =
        serde_json::to_vec(row).map_err(|_| anyhow::anyhow!("could not encode row checksum"))?;
    hash.update((record.len() as u64).to_be_bytes());
    hash.update(record);
    Ok(())
}
