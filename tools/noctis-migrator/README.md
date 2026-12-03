# Noctis migrator

This ETL slice imports 37 MariaDB tables into 37 PostgreSQL destinations.
The [source coverage matrix](source-coverage.csv) lists every base table
from the deployed MariaDB catalog observed on 2026-12-02 and identifies
the destination or outstanding mapping. Read-only catalog and aggregate
checks found 162 InnoDB tables, including 84 containing rows. Of those,
36 have import mappings, 3 are explicitly excluded, 1 needs a pending-job
handoff, and 44 have deferred data. Empty deferred tables are checked
again at runtime. Apply remains blocked while any deferred data exists.

The local source snapshot declares 84 table names across its schema and
migrations. Of those, 83 exist on the deployed schema and
`temp_voice_staff_roles_next` is a migration intermediate. Another 79
tables appear only in the deployed catalog. Use the deployed catalog for
the import gate.

| MariaDB input | PostgreSQL destination | Verified source evidence |
| --- | --- | --- |
| `guilds` | `guilds` | Both legacy `schema.sql` files and the dashboard writes that insert only a guild ID. Name and prefix can be null. |
| `member_xp` | `member_xp_details`, `member_progress` | Both legacy `schema.sql` files and the leveling writers. The composite guild/user key and nullable last XP timestamp are preserved. |
| `economy_wallets`, `reputation`, `reputation_events` | `member_progress`, `economy_bank_balances`, `reputation_events` | The progression projection combines source rows by guild and user, including economy-only users. Keep wallet/bank balances, last claims, reputation totals and attributed events. The source events have no numeric amount. |
| `member_xp_snapshots` | `member_xp_snapshots` | Legacy migration `050_member_xp_snapshots.sql` and the daily scheduler insert. Snapshots have a guild/date/user key and carry cumulative counters. Historical level is null. |
| `webhook_registry` | `webhook_registry` | Both legacy `schema.sql` files, migration `006_collaboration_tools.sql` and the webhook module insert. The webhook ID is unique and creator attribution can be null. |
| `audit_log_cursor`, `level_rewards` | Same names | The audit snowflake remains textual. All tier keys and the previous-role removal flag are preserved. |
| `voice_affinity` | `voice_affinity` | The target key uses bytewise text sorting. Pair counters and nullable last-meeting times are preserved. |
| `welcome_recruitment_messages` | `welcome_recruitment_messages` | The source user/channel identity is preserved and the subject is covered by guild-scoped export and erasure. |
| `daily_blessing_config` | `daily_blessing_config` | The Warsaw schedule and last local posting date match the M-05 duplicate-post guard. |
| `arpg_games`, `arpg_seasons`, `arpg_steam_player_samples` | Same names | Source game IDs resolve to stable slugs. Source metadata and microsecond timestamps are preserved. |
| Guild roster, LFG, TempVoice, Steam history and PoE2 reference tables | See the coverage matrix | Map role associations, source identifiers, actual consumer configuration keys, optional observations and exact values as typed fields. |

PostgreSQL migrations 0078–0080 preserve source metadata and nullability
while retaining the checksums of migrations 0070–0077. Imported guild
prefix metadata does not enable command routing. Enabling M-02 routing
requires a reviewed mapping of legacy enablement into the existing
`guild_module_settings` entry for `host.command_router`.

## Deferred source rows

| Source | Verified data contract | Required before import |
| --- | --- | --- |
| `scheduled_tasks` | The deployed source has recurring workers with no uniform guild or user fields. The same scheduler also accepts ad hoc tasks such as `send_message`. | Approve the [runtime handoff](ACTIVE-HANDOFF.md) for all ten active recurring kinds and require trusted attribution for subject-scoped work. Completed and failed tasks are ignored. |
| `pob_poe_oauth_tokens` | Legacy migration `062_pob_poe_oauth_tokens.sql` and the OAuth writer store one row per Discord user. Both token fields are non-null encrypted blobs. The table has no guild key. | Approve a destination scope and credential migration or re-authorization flow. Existing ciphertext requires the legacy key before any re-encryption. |
| `tickets.transcript_path` | Both schemas and migration `001_initial.sql` store a nullable file reference on the ticket row. The local ticket writer records open and close state, and the snapshot has a transcript command stub. The available source does not establish a file format or export inventory. Modmail messages are separate database rows with a nullable author ID, direction and message text. | Map legacy tickets into stable destination UUIDs and verify the transcript inventory and format. Resolve references within an approved local import root and persist content through `TranscriptCrypto` using the destination ticket and guild. |

`--dry-run` reports counts when it finds pending tasks, PoB credential rows or
nonempty ticket transcript references without reading their payloads,
ciphertext or paths into the CLI. The source account must have database-wide
SELECT on the reviewed schema. The coverage guard checks for missing or
hidden expected tables, unreviewed additions, and data in deferred tables.
Apply and verify refuse incomplete coverage. Dry-run reports known gaps
and validates the mapped rows it can read. Unverifiable reads of pending
jobs, PoB credential counts or ticket transcript counts stop all modes
before opening the PostgreSQL connection. Gateway events, dashboard
sessions, legacy schema history and command registrations are excluded.

Other domains covered by migrations 0070–0080 still need source mappings,
including global blessing content/counters, logging payloads, active
TempVoice state, archive media, PoB builds and aRPG delivery deduplication
state. The storage API provides guild-scoped erasure and a privacy
projection for dashboard integration.
It omits credential values, raw JSON payloads, free-form content and unrelated
users' IDs. Webhook erasure removes the creator attribution while preserving
the guild's webhook.

## Cutover and erasure

Rehearse on isolated copies. Use a dedicated PostgreSQL import role
for historical writes and keep its write access only through final
verification. Before exposing the target's data erasure workflow,
finish and stop all historical imports, then revoke the importer's
ability to write to that database. A replay after erasure can recreate
deleted records.

## Run locally

Apply the application's SQLx migrations through 0080 to an isolated
PostgreSQL database first. Set these environment variables for the CLI
process.

- `SOURCE_MYSQL_URL` for the MariaDB read-only account on the source
  fixture database.
- `TARGET_DATABASE_URL` for the PostgreSQL account on the fixture target.
- `INTEGRATION_CREDENTIAL_KEY` for the application's 32-byte integration
  credential key encoded as hex.
- `INTEGRATION_CREDENTIAL_ACTIVE_KEY_ID` for the application's active ID
  for that key. The default is `v1`.

```sh
cargo run --locked --manifest-path tools/noctis-migrator/Cargo.toml -- --dry-run
cargo run --locked --manifest-path tools/noctis-migrator/Cargo.toml -- --apply
cargo run --locked --manifest-path tools/noctis-migrator/Cargo.toml -- --verify
```

- `--dry-run` opens read-only snapshots, checks the destination schema
  and normalizes supported source rows without executing upserts.
- `--apply` processes batches of up to 1,000 rows inside one PostgreSQL
  transaction guarded by an advisory lock. Upserts preserve natural keys
  and skip unchanged rows, including existing credential ciphertext.
  Row counts and per-table SHA-256 sums of normalized data must match before
  it commits. A successful run records dataset names and row counts, and
  reports the number of row writes to destination datasets.
- `--verify` reads both databases and compares the same counts and checksums
  without writes. The target must contain exactly the expected rows in
  the mapped tables. The importer refuses extra rows and leaves them intact.

The source is read from one repeatable-read InnoDB snapshot in UTC.
Discord snowflakes preserve their unsigned value as decimal strings.
Webhook tokens are encrypted with `CredentialCrypto` and bound to the
destination guild, table, record and field. Verification decrypts in
memory and compares normalized values. The CLI reports table names,
aggregate row counts and sanitized error stages.

## Synthetic test

Start disposable MariaDB and PostgreSQL instances with a database named
`m03_fixture` on each. Set `NOCTIS_FIXTURE_MYSQL_URL` and
`NOCTIS_FIXTURE_POSTGRES_URL` to those database URLs with a numeric
loopback host and explicit port. Test accounts need permission to create
fixture databases. The MariaDB fixture account also creates a test reader
with access to scheduled tasks and no PoB access, scoped to the client host
reported by MariaDB. The test drops the reader after the visibility probes and
creates a fresh database on each instance. Stopping the disposable instances
discards the fixture databases.

```sh
cargo test --locked --manifest-path tools/noctis-migrator/Cargo.toml -- --include-ignored
```

In the MariaDB 11.8.10 and PostgreSQL 18.6 rehearsal, the first application
wrote 1,038 rows across 37 destinations. The second application wrote zero
destination rows and retained the encrypted webhook value. Verification
matched the counts and checksums for all 37 destinations and rejected a
deliberately modified target row. The test also checks that deferred and
unreviewed data prevent writes, that errors omit private fixture values,
and that guild-scoped export and erasure protect other guilds' records.
