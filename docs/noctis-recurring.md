# Imported Noctis recurring schedules

The host reads the ten job kinds from the [import handoff](../tools/noctis-migrator/ACTIVE-HANDOFF.md#recurring-schedules).
The staged rows are source evidence. Each keeps its exact pending timestamp
and retry limit. The runtime table holds the activated deadline, retry delay,
failure count, pause state, and completed occurrence counter. An import does
not create or advance a runtime row.

## Operator activation

Use the deployed binary with the target PostgreSQL `DATABASE_URL` and an
already migrated schema. The command uses database credentials and works
without a Discord token. Only the cutover operator should have this access.

```text
rusty-discord-bot --noctis-recurring status
rusty-discord-bot --noctis-recurring activate member_xp_snapshot --legacy-scheduler-stopped
rusty-discord-bot --noctis-recurring pause member_xp_snapshot
rusty-discord-bot --noctis-recurring resume member_xp_snapshot --legacy-scheduler-stopped
```

Check the staged times and retry limits in `status` against the final import.
Stop the legacy producer before attesting to the handoff. Activation copies
the imported timestamp even when it is already due. Calling activation again
keeps the existing deadline and progress. Resume an exhausted or paused row
after reconciling its effect and removing the failure. Resume retains the
original deadline and gives the occurrence a fresh retry budget. Pause each
handed-off producer and stop the RustyBot workers before restarting Noctis.
Reconcile any occurrence that committed during the stop.

## Execution and adapter contract

The normal bot process polls from PostgreSQL every five seconds. Processes
configured for a single development guild skip this cross-guild worker.
Independent replicas may poll. `FOR UPDATE SKIP LOCKED` gives one transaction ownership
of a due runtime row. The job kind and unchanged UTC deadline identify the
occurrence across attempts. The worker uses one database clock per claim
check. An adapter receives the same PostgreSQL transaction as the claim.
Its database effect and the next deadline commit together. The XP adapter
uses the existing snapshot query and advances 86,400 seconds from execution.
The original deadline and committed runtime row survive restart.

An effect error rolls back to a savepoint. The worker records the failed
attempt and bounded exponential backoff of 30 seconds to 15 minutes.
The pending deadline stays unchanged. After the imported attempt limit,
the row is exhausted and requires operator review. Loss of the database
session before commit rolls back the claim and effect. The next poll can
claim that occurrence again. Shutdown cancels polling and drops open
transactions as necessary.

Register an adapter in `src/scheduler/recurring.rs` only after it implements
attribution, retains the imported deadline, and has two-worker and restart
coverage. If a standalone timer serves native guilds, exclude the migrated
producer's scope while the supervised row is active.

| Owner | Job kinds | Adapter requirement |
| --- | --- | --- |
| M-02 | `member_xp_snapshot` | Ready. Uses the UTC snapshot day and existing tenant/user/day conflict key. |
| M-02 with M-03/M-05 | `data_retention` | Ready when staged policy windows have supported deletion contracts. See below. |
| M-04 | `poe2_stats_sync`, `poe2_economy_sync`, `poe2_meta_sync`, `poe2_builds_sync` | Fetch provider data with bounded read-only preparation. Persist the provider observation key and the typed snapshot/history in the claim transaction. Reconcile checksummed assets before marking completion. |
| M-05 | `voice_xp_tick`, `voice_affinity_tick`, `tempvoice_cleanup`, `daily_blessing` | Use verified live sessions and interval or guild settings from the staged job. Bind XP and affinity updates to an occurrence. Verify occupancy and reconcile ambiguous channel deletions and Discord deliveries before retry. |

External effects need a separate durable handoff with reconciliation against
the provider or Discord. A database row lock cannot establish exactly-once
delivery across a process crash. Existing M-04 and M-05 timers cannot be
activated through this worker until adapters implement those requirements.

## Retention scope

The supervised sweep deletes expired author-only archive rows
(`noctis_unscoped_archive`), expired attributed message previews
(`noctis_guild_message_cache`), and expired dashboard sessions. The two
imported stores use their original absolute expiry deadlines. Rows with a
future or absent expiry stay in place. The normal OAuth flow may still
reclaim expired sessions opportunistically.

Each occurrence deletes at most the configured batch size (default 500,
clamped to 1–10,000) from each table in one transaction. A full batch sets
the next occurrence one hour later. An empty or partial sweep uses the
imported interval with a one-hour floor and a one-day default.

Guild archive expiry stays with the M-05 ProBot lifecycle because imported
guild messages share its table and do not have a source ownership marker.
Stored attachment bytes, embedded authors, and archive cascades require a
media deletion and reconciliation contract before extending coverage.
Gateway event payloads, terminal Noctis scheduled tasks and source dashboard
sessions are excluded from replay. The job will stay staged if the
imported policy requests a positive deletion window for Modmail, automod,
voice state, diagnostic error history, voice affinity, or archived
attachments. If such a policy appears after activation, the worker pauses
the runtime row before deleting anything. Global accounts and privacy
erasure stay in their authenticated subject-scoped workflows.

## Isolated verification

Use an empty PostgreSQL database named `m02_recurring_fixture` on
`127.0.0.1` and point `M02_RECURRING_DATABASE_URL` at it. The fixture
exercises the normal worker with two independent connection pools, database session
loss, atomic rollback after a deletion error, retry exhaustion, operator
resume, deadline advancement and retention boundaries.

```shell
cargo test --locked --all-features --lib recurring_workers_preserve_schedule_across_failure_and_restart -- --ignored
```
