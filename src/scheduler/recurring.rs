//! Operator activation and transactional execution of imported Noctis schedules.

mod retention;

use std::time::Duration;

use anyhow::{Context as _, Result, bail, ensure};
use jiff::SignedDuration;
use serenity::all::{Http, MessageId};
use sqlx::{Acquire, PgPool, Postgres, Transaction, postgres::PgPoolOptions};
use tokio::{sync::broadcast, time::MissedTickBehavior};

use crate::{
    datetime::Timestamp,
    discord::{
        noctis_community::snowflake,
        noctis_recurring::{self, BlessingOutcome, CommunityDiscord, VoiceTick},
    },
    integrations::providers::gaming_hub::poe2_recurring::{self, SourceStatus},
    storage::Storage,
};

use self::retention::RetentionPolicy;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RecurringKind {
    DailyBlessing,
    DataRetention,
    MemberXpSnapshot,
    Poe2Builds,
    Poe2Economy,
    Poe2Meta,
    Poe2Stats,
    TempVoiceCleanup,
    VoiceAffinity,
    VoiceXp,
}

impl RecurringKind {
    const ALL: [Self; 10] = [
        Self::DailyBlessing,
        Self::DataRetention,
        Self::MemberXpSnapshot,
        Self::Poe2Builds,
        Self::Poe2Economy,
        Self::Poe2Meta,
        Self::Poe2Stats,
        Self::TempVoiceCleanup,
        Self::VoiceAffinity,
        Self::VoiceXp,
    ];

    fn key(self) -> &'static str {
        match self {
            Self::DailyBlessing => "daily_blessing",
            Self::DataRetention => "data_retention",
            Self::MemberXpSnapshot => "member_xp_snapshot",
            Self::Poe2Builds => "poe2_builds_sync",
            Self::Poe2Economy => "poe2_economy_sync",
            Self::Poe2Meta => "poe2_meta_sync",
            Self::Poe2Stats => "poe2_stats_sync",
            Self::TempVoiceCleanup => "tempvoice_cleanup",
            Self::VoiceAffinity => "voice_affinity_tick",
            Self::VoiceXp => "voice_xp_tick",
        }
    }

    fn from_key(key: &str) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.key() == key)
            .context("unknown Noctis recurring job kind")
    }

    fn has_executor(self) -> bool {
        !matches!(
            poe2_recurring::source_status(self.key()),
            SourceStatus::Blocked(_)
        )
    }

    fn guild_scoped(self) -> bool {
        matches!(
            self,
            Self::DailyBlessing | Self::TempVoiceCleanup | Self::VoiceAffinity | Self::VoiceXp
        )
    }
}

#[derive(Default)]
struct Adapters<'a> {
    community: Option<CommunityDiscord<'a>>,
    economy_online: bool,
    #[cfg(test)]
    economy_fixture: Option<&'a crate::integrations::providers::gaming_hub::PoeEconomy>,
}

impl Adapters<'_> {
    async fn prepare_economy(&self) -> Result<poe2_recurring::PreparedEconomy> {
        #[cfg(test)]
        if let Some(economy) = self.economy_fixture {
            return poe2_recurring::prepare_from(economy).await;
        }
        poe2_recurring::prepare_economy().await
    }
}

enum Effect {
    Next(Timestamp),
    NeedsReconciliation,
}

impl Effect {
    fn after(now: Timestamp, seconds: i64) -> Result<Self> {
        Ok(Self::Next(
            now.checked_add(SignedDuration::from_secs(seconds))?,
        ))
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum RunOutcome {
    Idle,
    Completed,
    RetryScheduled,
    Blocked,
}

#[derive(sqlx::FromRow)]
struct DueOccurrence {
    due_at: Timestamp,
    scope_guild_id: Option<String>,
    failed_attempts: i64,
    max_attempts: i64,
}

async fn execute(
    kind: RecurringKind,
    tx: &mut Transaction<'_, Postgres>,
    started_at: Timestamp,
    retention: Option<RetentionPolicy>,
    due: &DueOccurrence,
    context: (&PgPool, &Adapters<'_>),
) -> Result<Effect> {
    let (pool, adapters) = context;
    match kind {
        RecurringKind::MemberXpSnapshot => {
            Storage::write_noctis_xp_snapshot(tx, started_at).await?;
            Effect::after(started_at, 86_400)
        }
        RecurringKind::DataRetention => {
            let interval = retention
                .context("missing retention policy for the claimed job")?
                .sweep(tx, started_at)
                .await?;
            Effect::after(started_at, interval)
        }
        RecurringKind::Poe2Economy => {
            let snapshot = adapters.prepare_economy().await?;
            poe2_recurring::publish_economy(tx, &snapshot).await?;
            Effect::after(started_at, poe2_recurring::ECONOMY_INTERVAL_SECONDS)
        }
        RecurringKind::VoiceXp
        | RecurringKind::VoiceAffinity
        | RecurringKind::TempVoiceCleanup
        | RecurringKind::DailyBlessing => {
            let discord = adapters
                .community
                .as_ref()
                .context("missing live Discord adapter")?;
            let guild = due
                .scope_guild_id
                .as_deref()
                .context("missing operator-approved guild")?;
            match kind {
                RecurringKind::DailyBlessing => {
                    let result = discord
                        .daily_blessing(pool, guild, due.due_at, started_at)
                        .await?;
                    Ok(match result {
                        BlessingOutcome::Complete { next_run_at } => Effect::Next(next_run_at),
                        BlessingOutcome::NeedsReconciliation => Effect::NeedsReconciliation,
                    })
                }
                RecurringKind::TempVoiceCleanup => {
                    let interval = discord.tempvoice_cleanup(tx, started_at, guild).await?;
                    Effect::after(started_at, interval)
                }
                _ => {
                    let voice = if kind == RecurringKind::VoiceXp {
                        VoiceTick::Xp
                    } else {
                        VoiceTick::Affinity
                    };
                    discord.voice_tick(tx, voice, guild).await?;
                    Effect::after(started_at, 60)
                }
            }
        }
        _ => bail!("executor is unavailable"),
    }
}

async fn complete(
    tx: &mut Transaction<'_, Postgres>,
    kind: RecurringKind,
    next_run_at: Timestamp,
) -> Result<()> {
    sqlx::query(
        "UPDATE public.noctis_recurring_runtime
         SET next_run_at = $2, completed_runs = completed_runs + 1,
             failed_attempts = 0, retry_at = NULL, paused = FALSE
         WHERE job_kind = $1",
    )
    .bind(kind.key())
    .bind(next_run_at)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// A row lock owns one occurrence. A savepoint rolls back a failed effect
/// while the outer transaction persists its retry. A lost session rolls
/// back both the effect and the claim.
pub(crate) async fn run_due_kind(
    pool: &PgPool,
    kind: RecurringKind,
    now: Timestamp,
) -> Result<RunOutcome> {
    run_due_with(pool, kind, now, &Adapters::default()).await
}

async fn run_due_with(
    pool: &PgPool,
    kind: RecurringKind,
    now: Timestamp,
    adapters: &Adapters<'_>,
) -> Result<RunOutcome> {
    if !kind.has_executor() {
        return Ok(RunOutcome::Blocked);
    }
    if kind == RecurringKind::Poe2Economy && !adapters.economy_online {
        return Ok(RunOutcome::Idle);
    }
    let community = kind.guild_scoped();
    if community {
        // A gateway outage is idle time, not an exhausted occurrence.
        let Some(discord) = &adapters.community else {
            return Ok(RunOutcome::Idle);
        };
        if discord.ensure_ready().await.is_err() {
            return Ok(RunOutcome::Idle);
        }
    }

    let mut tx = pool.begin().await?;
    sqlx::query("SET LOCAL statement_timeout = '8s'")
        .execute(&mut *tx)
        .await?;
    let due = sqlx::query_as::<_, DueOccurrence>(
        "SELECT r.next_run_at AS due_at, r.scope_guild_id, COALESCE(r.failed_attempts, s.attempt_count) AS failed_attempts, s.max_attempts
         FROM public.noctis_recurring_runtime r
         JOIN public.noctis_recurring_schedules s USING (job_kind)
         WHERE r.job_kind = $1 AND NOT r.paused AND r.next_run_at <= $2
           AND (NOT $3 OR r.scope_guild_id IS NOT NULL)
           AND (r.retry_at IS NULL OR r.retry_at <= $2)
           AND COALESCE(r.failed_attempts, s.attempt_count) < s.max_attempts
         FOR UPDATE OF r SKIP LOCKED",
    )
    .bind(kind.key())
    .bind(now)
    .bind(community)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(due) = due else {
        tx.rollback().await?;
        return Ok(RunOutcome::Idle);
    };

    let retention = if kind == RecurringKind::DataRetention {
        let policy = RetentionPolicy::load(&mut tx).await?;
        if let Err(error) = policy.validate() {
            sqlx::query(
                "UPDATE public.noctis_recurring_runtime SET paused = TRUE WHERE job_kind = $1",
            )
            .bind(kind.key())
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
            tracing::warn!(job = kind.key(), %error, "Noctis retention paused");
            return Ok(RunOutcome::Blocked);
        }
        Some(policy)
    } else {
        None
    };

    let mut effect = tx.begin().await?;
    let result = tokio::time::timeout(
        Duration::from_secs(90),
        execute(kind, &mut effect, now, retention, &due, (pool, adapters)),
    )
    .await
    .map_err(anyhow::Error::from)
    .and_then(|effect| effect);
    let outcome = match result {
        Ok(Effect::Next(next_run_at)) => {
            ensure!(
                next_run_at > due.due_at,
                "next recurring deadline must follow the claimed occurrence"
            );
            effect.commit().await?;
            complete(&mut tx, kind, next_run_at).await?;
            RunOutcome::Completed
        }
        Ok(Effect::NeedsReconciliation) => {
            effect.rollback().await?;
            sqlx::query(
                "UPDATE public.noctis_recurring_runtime SET paused = TRUE WHERE job_kind = $1",
            )
            .bind(kind.key())
            .execute(&mut *tx)
            .await?;
            tracing::warn!(
                job = kind.key(),
                "Noctis delivery requires operator reconciliation"
            );
            RunOutcome::Blocked
        }
        Err(error) => {
            effect.rollback().await?;
            let failures = due.failed_attempts + 1;
            let retry_at = if failures < due.max_attempts {
                let delay = (30 * (1_i64 << (failures - 1).min(5))).min(900);
                Some(now.checked_add(SignedDuration::from_secs(delay))?)
            } else {
                None
            };
            sqlx::query(
                "UPDATE public.noctis_recurring_runtime
                 SET failed_attempts = $2, retry_at = $3 WHERE job_kind = $1",
            )
            .bind(kind.key())
            .bind(failures)
            .bind(retry_at)
            .execute(&mut *tx)
            .await?;
            let db_error = error
                .downcast_ref::<sqlx::Error>()
                .and_then(sqlx::Error::as_database_error)
                .and_then(|error| error.code());
            tracing::warn!(
                job = kind.key(),
                failures,
                max_attempts = due.max_attempts,
                sqlstate = db_error.as_deref(),
                "Noctis recurring effect failed"
            );
            if retry_at.is_some() {
                RunOutcome::RetryScheduled
            } else {
                RunOutcome::Blocked
            }
        }
    };
    tx.commit().await?;
    tracing::debug!(job = kind.key(), due_at = %due.due_at, ?outcome, "Noctis recurring occurrence settled");
    Ok(outcome)
}

async fn poll(pool: &PgPool, adapters: &Adapters<'_>) {
    for kind in RecurringKind::ALL
        .into_iter()
        .filter(|kind| kind.has_executor())
    {
        let result = async {
            // Use one database clock across replicas, including after a restart.
            let now: Timestamp = sqlx::query_scalar("SELECT clock_timestamp()")
                .fetch_one(pool)
                .await?;
            run_due_with(pool, kind, now, adapters).await
        }
        .await;
        if let Err(error) = result {
            let db_error = error
                .downcast_ref::<sqlx::Error>()
                .and_then(sqlx::Error::as_database_error)
                .and_then(|error| error.code());
            tracing::warn!(
                job = kind.key(),
                sqlstate = db_error.as_deref(),
                "Noctis recurring poll failed"
            );
        }
    }
}

/// Start the normal runtime worker. Staged schedules are inert before activation.
pub async fn run_worker(storage: Storage, mut shutdown: broadcast::Receiver<()>) {
    let Storage::Postgres(store) = storage else {
        return;
    };
    supervise(
        store.pool(),
        &mut shutdown,
        Duration::from_secs(5),
        &Adapters::default(),
    )
    .await;
}

pub(crate) async fn run_live_worker(
    storage: Storage,
    community: Option<CommunityDiscord<'_>>,
    mut shutdown: broadcast::Receiver<()>,
) {
    let Storage::Postgres(store) = storage else {
        return;
    };
    let adapters = Adapters {
        community,
        economy_online: true,
        #[cfg(test)]
        economy_fixture: None,
    };
    supervise(
        store.pool(),
        &mut shutdown,
        Duration::from_secs(5),
        &adapters,
    )
    .await;
}

async fn supervise(
    pool: &PgPool,
    shutdown: &mut broadcast::Receiver<()>,
    interval: Duration,
    adapters: &Adapters<'_>,
) {
    let mut ticks = tokio::time::interval(interval);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            biased;
            _ = shutdown.recv() => return,
            _ = async { ticks.tick().await; poll(pool, adapters).await; } => {}
        }
    }
}

async fn activate(
    pool: &PgPool,
    kind: RecurringKind,
    resume: bool,
    guild: Option<&str>,
) -> Result<()> {
    if let SourceStatus::Blocked(reason) = poe2_recurring::source_status(kind.key()) {
        bail!("{reason}");
    }
    ensure!(
        kind.guild_scoped() == guild.is_some(),
        "community jobs require --guild and global jobs use their imported global scope"
    );
    guild.map(snowflake).transpose()?;

    let mut tx = pool.begin().await?;
    if let Some(guild) = guild {
        noctis_recurring::lock_takeover(&mut tx, kind.key(), guild).await?;
    }
    let staged = sqlx::query_scalar::<_, Option<String>>(
        "SELECT guild_id FROM public.noctis_recurring_schedules WHERE job_kind = $1 FOR SHARE",
    )
    .bind(kind.key())
    .fetch_optional(&mut *tx)
    .await?
    .context("Noctis schedule has not been staged")?;
    ensure!(
        staged.as_deref().is_none_or(|id| Some(id) == guild),
        "the guild must match the imported scope"
    );
    if let Some(guild) = guild {
        let found: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM public.guilds WHERE guild_id = $1)")
                .bind(guild)
                .fetch_one(&mut *tx)
                .await?;
        ensure!(
            found,
            "the takeover guild must exist in the mapped guild registry"
        );
    }
    if kind == RecurringKind::DataRetention {
        RetentionPolicy::load(&mut tx).await?.validate()?;
    }
    if kind == RecurringKind::DailyBlessing {
        let ready: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM daily_blessing_config WHERE guild_id = $1 AND enabled
             AND channel_id IS NOT NULL AND settings->'use_global_catalog' = 'true')",
        )
        .bind(guild)
        .fetch_one(&mut *tx)
        .await?;
        ensure!(
            ready,
            "enable the global Daily Blessing catalog in the assigned guild"
        );
        let pending: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM noctis_blessing_pending_delivery WHERE sent_at IS NULL)",
        )
        .fetch_one(&mut *tx)
        .await?;
        ensure!(
            !pending,
            "resolve the pending delivery with confirm-blessing before activating or resuming"
        );
    }

    if resume {
        let update = sqlx::query(
            "UPDATE public.noctis_recurring_runtime r
             SET paused = FALSE, failed_attempts = 0, retry_at = NULL
             FROM public.noctis_recurring_schedules s
             WHERE r.job_kind = $1 AND s.job_kind = r.job_kind
               AND r.scope_guild_id IS NOT DISTINCT FROM $2
               AND (r.paused OR COALESCE(r.failed_attempts, s.attempt_count) >= s.max_attempts)",
        )
        .bind(kind.key())
        .bind(guild)
        .execute(&mut *tx)
        .await?;
        ensure!(
            update.rows_affected() == 1,
            "schedule is not paused or exhausted in the requested scope"
        );
    } else {
        // Native voice accounting may have awarded the current minute just
        // before acquiring the exclusive takeover lock. Preserve the due time
        // and make the first supervised attempt eligible at the next minute.
        let not_before: Option<Timestamp> = if matches!(
            kind,
            RecurringKind::VoiceXp | RecurringKind::VoiceAffinity
        ) {
            sqlx::query_scalar(
                "SELECT date_trunc('minute', clock_timestamp()) + interval '1 minute'
                 FROM module_kv WHERE guild_id = $1 AND module_id = 'noctis_community'
                   AND key = 'voice_minute' AND updated_at >= date_trunc('minute', clock_timestamp())",
            ).bind(guild).fetch_optional(&mut *tx).await?
        } else {
            None
        };
        sqlx::query(
            "INSERT INTO public.noctis_recurring_runtime AS r (job_kind, next_run_at, failed_attempts, scope_guild_id, retry_at)
             SELECT job_kind, initial_run_at, attempt_count, $2, $3
             FROM public.noctis_recurring_schedules WHERE job_kind = $1
             ON CONFLICT (job_kind) DO UPDATE SET scope_guild_id = EXCLUDED.scope_guild_id,
                 retry_at = COALESCE(r.retry_at, EXCLUDED.retry_at)
             WHERE r.scope_guild_id IS NULL AND EXCLUDED.scope_guild_id IS NOT NULL",
        ).bind(kind.key()).bind(guild).bind(not_before).execute(&mut *tx).await?;
        let actual: Option<String> = sqlx::query_scalar(
            "SELECT scope_guild_id FROM public.noctis_recurring_runtime WHERE job_kind = $1",
        )
        .bind(kind.key())
        .fetch_one(&mut *tx)
        .await?;
        ensure!(
            actual.as_deref() == guild,
            "schedule already belongs to a different takeover scope"
        );
    }
    tx.commit().await?;
    Ok(())
}

async fn settle_blessing(
    pool: &PgPool,
    http: &Http,
    guild: &str,
    message: MessageId,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    let due: Timestamp = sqlx::query_scalar(
        "SELECT next_run_at FROM public.noctis_recurring_runtime
         WHERE job_kind = 'daily_blessing' AND scope_guild_id = $1 FOR UPDATE",
    )
    .bind(guild)
    .fetch_optional(&mut *tx)
    .await?
    .context("the requested guild does not own the active Blessing schedule")?;
    let next = tokio::time::timeout(
        Duration::from_secs(30),
        noctis_recurring::confirm_blessing(&mut tx, http, guild, due, message),
    )
    .await??;
    ensure!(next > due, "invalid deadline in the Blessing receipt");
    complete(&mut tx, RecurringKind::DailyBlessing, next).await?;
    tx.commit().await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct ScheduleStatus {
    job_kind: String,
    scope_guild_id: Option<String>,
    delivery_pending: bool,
    initial_run_at: Timestamp,
    next_run_at: Option<Timestamp>,
    retry_at: Option<Timestamp>,
    failed_attempts: i64,
    max_attempts: i64,
    completed_runs: i64,
    paused: bool,
}

impl ScheduleStatus {
    fn state(&self, ready: bool) -> &'static str {
        if self.next_run_at.is_none() {
            "staged"
        } else if self.delivery_pending {
            "delivery_pending"
        } else if self.paused {
            "paused"
        } else if !ready {
            "blocked"
        } else if self.failed_attempts >= self.max_attempts {
            "exhausted"
        } else if self.retry_at.is_some() {
            "retry_wait"
        } else {
            "active"
        }
    }
}

async fn status(pool: &PgPool) -> Result<()> {
    let records = sqlx::query_as::<_, ScheduleStatus>(
        "SELECT s.job_kind, r.scope_guild_id, s.initial_run_at, r.next_run_at, r.retry_at,
                EXISTS (SELECT 1 FROM noctis_blessing_pending_delivery b WHERE s.job_kind = 'daily_blessing'
                    AND b.guild_id = r.scope_guild_id AND b.scheduled_for = r.next_run_at
                    AND b.sent_at IS NULL) AS delivery_pending,
                COALESCE(r.failed_attempts, s.attempt_count) AS failed_attempts, s.max_attempts,
                COALESCE(r.completed_runs, 0) AS completed_runs, COALESCE(r.paused, FALSE) AS paused
         FROM public.noctis_recurring_schedules s LEFT JOIN public.noctis_recurring_runtime r USING (job_kind)
         ORDER BY s.job_kind",
    )
    .fetch_all(pool)
    .await?;
    for record in records {
        let kind = RecurringKind::from_key(&record.job_kind)?;
        let readiness =
            if let SourceStatus::Blocked(reason) = poe2_recurring::source_status(kind.key()) {
                reason.to_owned()
            } else if kind.guild_scoped() && record.scope_guild_id.is_none() {
                "operator must bind a mapped guild".to_owned()
            } else if kind == RecurringKind::DataRetention {
                let mut tx = pool.begin().await?;
                let policy = RetentionPolicy::load(&mut tx).await?;
                tx.rollback().await?;
                policy
                    .validate()
                    .map_or_else(|error| error.to_string(), |()| "ready".to_owned())
            } else {
                "ready".to_owned()
            };
        println!(
            "{} {} guild={} initial={} next={} retry={} attempts={}/{} completed={} readiness={}",
            record.job_kind,
            record.state(readiness == "ready"),
            record.scope_guild_id.as_deref().unwrap_or("-"),
            record.initial_run_at,
            record
                .next_run_at
                .map_or_else(|| "-".to_owned(), |value| value.to_string()),
            record
                .retry_at
                .map_or_else(|| "-".to_owned(), |value| value.to_string()),
            record.failed_attempts,
            record.max_attempts,
            record.completed_runs,
            readiness,
        );
    }
    Ok(())
}

enum OperatorAction {
    Status,
    Activate {
        kind: RecurringKind,
        resume: bool,
        guild: Option<String>,
    },
    Pause(RecurringKind),
    ConfirmBlessing {
        guild: String,
        message: MessageId,
    },
}

impl OperatorAction {
    fn parse(args: &[String]) -> Result<Self> {
        let args: Vec<_> = args.iter().map(String::as_str).collect();
        match args.as_slice() {
            ["status"] => Ok(Self::Status),
            [
                verb @ ("activate" | "resume"),
                key,
                "--legacy-scheduler-stopped",
            ] => Ok(Self::Activate {
                kind: RecurringKind::from_key(key)?,
                resume: *verb == "resume",
                guild: None,
            }),
            [
                verb @ ("activate" | "resume"),
                key,
                "--guild",
                guild,
                "--legacy-scheduler-stopped",
            ] => Ok(Self::Activate {
                kind: RecurringKind::from_key(key)?,
                resume: *verb == "resume",
                guild: Some((*guild).to_owned()),
            }),
            [
                "confirm-blessing",
                guild,
                message,
                "--legacy-scheduler-stopped",
            ] => {
                snowflake(guild)?;
                Ok(Self::ConfirmBlessing {
                    guild: (*guild).to_owned(),
                    message: MessageId::new(snowflake(message)?),
                })
            }
            ["pause", key] => Ok(Self::Pause(RecurringKind::from_key(key)?)),
            _ => bail!(
                "usage: --noctis-recurring status | pause KIND | \
                 (activate|resume) KIND [--guild GUILD] --legacy-scheduler-stopped | \
                 confirm-blessing GUILD MESSAGE --legacy-scheduler-stopped"
            ),
        }
    }
}

/// Execute an operator-only CLI command using the database credentials.
/// Only Blessing confirmation also needs the bot's Discord credentials.
pub async fn run_operator_command(args: &[String]) -> Result<()> {
    let action = OperatorAction::parse(args)?;
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(&std::env::var("DATABASE_URL").context("DATABASE_URL is required")?)
        .await?;
    match action {
        OperatorAction::Status => status(&pool).await,
        OperatorAction::Activate {
            kind,
            resume,
            guild,
        } => activate(&pool, kind, resume, guild.as_deref()).await,
        OperatorAction::ConfirmBlessing { guild, message } => {
            let token = crate::config::optional_non_empty("DISCORD_TOKEN")
                .context("DISCORD_TOKEN is required to verify the receipt")?;
            let http = Http::new(&token);
            settle_blessing(&pool, &http, &guild, message).await
        }
        OperatorAction::Pause(kind) => {
            let changed = sqlx::query(
                "UPDATE public.noctis_recurring_runtime SET paused = TRUE WHERE job_kind = $1",
            )
            .bind(kind.key())
            .execute(&pool)
            .await?;
            ensure!(
                changed.rows_affected() == 1,
                "schedule has no active runtime row"
            );
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod wiring_tests;
