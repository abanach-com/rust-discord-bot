# Noctis migrator

This ETL slice imports guild metadata, current and historical XP, and
webhook credentials into an isolated PostgreSQL target. The mappings
use legacy repository schema definitions and the local snapshot's write
paths. Compare the deployed schema and its active datasets against this
contract before any cutover.

| MariaDB input | PostgreSQL destination | Verified source evidence |
| --- | --- | --- |
| `guilds` | `guilds` | Both legacy `schema.sql` files and the dashboard writes that insert only a guild ID. Name and prefix can be null. |
| `member_xp` | `member_xp_details`, `member_progress` | Both legacy `schema.sql` files and the leveling writers. The composite guild/user key and nullable last XP timestamp are preserved. |
| `member_xp_snapshots` | `member_xp_snapshots` | Legacy migration `050_member_xp_snapshots.sql` and the daily scheduler insert. Snapshots have a guild/date/user key and carry cumulative counters. Historical level is null. |
| `webhook_registry` | `webhook_registry` | Both legacy `schema.sql` files, migration `006_collaboration_tools.sql` and the webhook module insert. The webhook ID is unique and creator attribution can be null. |

PostgreSQL migration 0078 preserves the confirmed metadata and nullability
while retaining the checksums of migrations 0070–0077. Imported guild
prefix metadata does not enable command routing. Enabling M-02 routing
requires a reviewed mapping of legacy enablement into the existing
`guild_module_settings` entry for `host.command_router`.

## Deferred source rows

| Source | Verified data contract | Required before import |
| --- | --- | --- |
| `scheduled_tasks` | Both schemas, migrations `001_initial.sql` and `002_scheduler_runtime.sql`, the scheduler and the reminder writer show an unsigned task ID, type, JSON text, attempt count, and nullable terminal timestamps. There are no uniform guild and user fields. In particular, `send_message` can carry just a channel ID and content. | Attribute each supported task kind to its guild and subjects using trusted identifiers and define its destination handler. Completed and failed tasks are ignored. |
| `pob_poe_oauth_tokens` | Legacy migration `062_pob_poe_oauth_tokens.sql` and the OAuth writer store one row per Discord user. Both token fields are non-null encrypted blobs. The table has no guild key. | Approve a destination scope and credential migration or re-authorization flow. Existing ciphertext requires the legacy key before any re-encryption. |
| `tickets.transcript_path` | Both schemas and migration `001_initial.sql` store a nullable file reference on the ticket row. The local ticket writer records open and close state, and the snapshot has a transcript command stub. The available source does not establish a file format or export inventory. Modmail messages are separate database rows with a nullable author ID, direction and message text. | Map legacy tickets into stable destination UUIDs and verify the transcript inventory and format. Resolve references within an approved local import root and persist content through `TranscriptCrypto` using the destination ticket and guild. |

`--dry-run` reports counts when it finds pending tasks, PoB credential rows or
nonempty ticket transcript references without reading their payloads,
ciphertext or paths into the CLI. The source account must be able to
see each deferred table and run its aggregate count query. The PoB check
only executes COUNT(*).
MariaDB can hide a table from the account's metadata. A missing metadata
entry leaves the source unverifiable. All modes then fail before
connecting to PostgreSQL, including `--dry-run` with an incomplete
validation result. `--apply` and `--verify` also fail when the checks
find deferred rows. The migration does not activate the job staging
table. Dashboard sessions and raw gateway events are skipped.

The legacy checkout and local snapshot cover part of the production
schema history. Other domains covered by migrations 0070–0077 still
need source mappings. The application storage API provides guild-scoped
erasure and a privacy projection for the authenticated dashboard export.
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

Apply the application's SQLx migrations through 0078 to an isolated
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
  it commits. The successful run records dataset names and row counts.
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
reported by MariaDB and protected by a random password for each run. The test
drops the reader before checking the visibility probe results. It creates a
fresh database on each instance. Stopping the disposable instances discards
the fixture databases.

```sh
cargo test --locked --manifest-path tools/noctis-migrator/Cargo.toml -- --include-ignored
```
