# Noctis migrator

The first ETL slice imports guild metadata, current and historical XP,
pending reminders, webhook credentials and Path of Building OAuth
credentials into an isolated PostgreSQL target. Its MariaDB column
contract is defined by the typed mappings in `src/datasets.rs` and the
synthetic schema in `tests/source_fixture.sql`. Check the contract against
reviewed schema-only metadata before adding legacy mappings or preparing
a cutover.

| MariaDB input | PostgreSQL destination |
| --- | --- |
| `guilds` | `guilds` |
| `member_xp` | `member_xp_details`, `member_progress` |
| `member_xp_snapshots` | `member_xp_snapshots` |
| `scheduled_tasks` | `noctis_pending_jobs` for pending reminders |
| `webhook_registry` | `webhook_registry` |
| `pob_poe_oauth_tokens` | `pob_poe_oauth_tokens` |

The scheduled-jobs staging table has no scheduler consumer. Completed
and failed tasks, raw gateway events and dashboard sessions are skipped.
Unknown pending job types fail validation. Command prefix metadata is
imported into `guilds`. Enabling M-02 routing requires an explicitly
reviewed mapping of legacy enablement into the existing
`guild_module_settings` entry for `host.command_router`.

Other domains covered by migrations 0070–0077 still need source mappings.
This includes ticket and transcript import, scheduler job activation,
media copying and erasure of the copied media blobs. The application
storage API provides a guild-scoped Noctis privacy projection and erasure.
The dashboard needs to include that projection in the existing authenticated
privacy export response. The projection omits plaintext and encrypted
credentials, raw JSON payloads, free-form content and unrelated users' IDs.

## Run locally

Apply the application's SQLx migrations to an isolated PostgreSQL database
first. Set these environment variables for the CLI process.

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
  and normalizes each source row without executing upserts.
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
Credential values are encrypted with `CredentialCrypto` and bound to the
destination guild, table, record and field. Verification decrypts in
memory and compares normalized values. The CLI reports dataset names,
aggregate row counts and sanitized error stages.

## Synthetic test

Start disposable MariaDB and PostgreSQL instances with a database named
`m03_fixture` on each. Set `NOCTIS_FIXTURE_MYSQL_URL` and
`NOCTIS_FIXTURE_POSTGRES_URL` to those database URLs with a numeric
loopback host and explicit port. Test accounts need permission to create
new fixture databases on those instances. The test creates a fresh database
on each instance. Stopping the disposable instances removes the test data.

```sh
cargo test --locked --manifest-path tools/noctis-migrator/Cargo.toml -- --include-ignored
```
