# Noctis migrator

The migrator defines 70 direct projections. Some projections combine inputs
from multiple source tables or write different parts of a table to separate
destinations.
The [source coverage matrix](source-coverage.csv) lists 162 MariaDB tables.
At the 2026-12-02 catalog review, 84 contained rows. Applying the current
matrix to those 84 gives 66 marked for import, 15 deferred and 3 excluded.
The importer checks whether deferred tables contain rows on each run.
A populated deferred table blocks both `--apply` and `--verify`.

Tables marked for import can still contain unsupported rows. For example,
the importer stages ten supported recurring job kinds for operator activation.
For archived guild messages, it restores verified reply links and records flags
for unresolved replies and unverified embeds. Reconcile those flags and verify
the retained media against the frozen manifest before accepting the archive.
See the [archive handoff](ACTIVE-HANDOFF.md#archive-coverage-against-the-reviewed-source-snapshot).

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
| Global accounts, PoB and Daily Blessing | `noctis_global_*` | Preserve native global scope, build history, original visibility, and aggregate usage without adding guild IDs or fabricating deliveries. |
| PoE2 affix tiers and market quotes | `noctis_poe2_affix_tiers`, `noctis_poe2_economy_quotes` | Preserve category and group tier identity, original keys, and independent league and currency identities. Compare market floats from the MariaDB wire values. |
| `scheduled_tasks` | `noctis_recurring_schedules` | Stage the 10 known recurring kinds with their original next-run timestamp, retry counters and typed parameters. Idle stage has no external effects. |
| Network monitors, sources and items | `arpg_network_monitors`, typed history and M-05 monitor tables | Preserve independent monitor scope, compare legacy binary SHA-256 identities, derive supported Steam cursors and seed seen keys across all historical delivery states. |
| Logging snapshots | `logging_*_state` | Preserve the normalized fields read by M-05 change comparisons, including canonical permission masks and sorted role IDs. |
| Unscoped archive messages | `noctis_unscoped_archive` | Author-only export and deletion with original retention and account-bound encryption. Guild archive rows remain deferred. |
| PoE2 historical data | `noctis_poe2_*` | Preserve league-level ascendancy percentages, anchored exclusion sets, system recipes, ordered public builds and asset observations. Assets still require file verification. |
| Portal branding, taxonomies and game catalog | Typed CMS and catalog tables | Preserve scoped parent relationships, editor attribution and original public visibility. The global catalog contains no active role or channel binding. |
| MemberLinks profiles | `linked_accounts` | Preserve unverified profile identity and ownership in the source guild. See the [MemberLinks replay contract](ACTIVE-HANDOFF.md#memberlinks-replay). |
| Wiki pages, revisions and editor grants | `knowledge_pages`, `knowledge_page_revisions`, `knowledge_editors` | Stage the plain-summary subset for editorial review. Preserve both source heads and guild-scoped edit grants. See the [Wiki replay contract](ACTIVE-HANDOFF.md#wiki-replay). |
| Guild message preview and completed backfill | `noctis_guild_message_cache`, `noctis_archive_backfill_runs` | Retain attributed previews within their original deadline. Guild-wide completion history never enters the live per-channel queue. |

PostgreSQL migrations 0078–0083 and 0085–0086 preserve source metadata and nullability
while retaining the checksums of migrations 0070–0077. Imported guild
prefix metadata does not enable command routing. Enabling M-02 routing
requires a reviewed mapping of legacy enablement into the existing
`guild_module_settings` entry for `host.command_router`.

## Deferred source rows

| Source | Verified data contract | Required before import |
| --- | --- | --- |
| Unrecognized pending jobs | Ad hoc operations such as `send_message` need an authenticated subject and authorized destination. | Implement a typed handoff for that job before enabling it. Active unsettled claims or nonempty diagnostics also stop replay. |
| `pob_poe_oauth_tokens` | Legacy migration `062_pob_poe_oauth_tokens.sql` and the OAuth writer store one row per Discord user. Both token fields are non-null encrypted blobs. The table has no guild key. | Approve a destination scope and credential migration or re-authorization flow. Existing ciphertext requires the legacy key before any re-encryption. |
| `tickets.transcript_path` | Both schemas and migration `001_initial.sql` store a nullable file reference on the ticket row. The local ticket writer records open and close state, and the snapshot has a transcript command stub. The available source does not establish a file format or export inventory. Modmail messages are separate database rows with a nullable author ID, direction and message text. | Map legacy tickets into stable destination UUIDs and verify the transcript inventory and format. Resolve references within an approved local import root and persist content through `TranscriptCrypto` using the destination ticket and guild. |

`--dry-run` reports counts for unrecognized pending tasks, PoB credential rows or
nonempty ticket transcript references without reading their payloads,
ciphertext or paths into the CLI. The supported recurring tasks are
validated from typed allowlists of scalar parameters. The source account must have database-wide
SELECT on the reviewed schema. The coverage guard checks for missing or
hidden expected tables, unreviewed additions, and data in deferred tables.
Apply and verify refuse incomplete coverage. Dry-run reports known gaps
and validates the mapped rows it can read. Unverifiable reads of pending
jobs, PoB credential counts or ticket transcript counts stop all modes
before opening the PostgreSQL connection. Gateway events, dashboard
sessions, legacy schema history and command registrations are excluded.

Other domains still need source mappings, including logging payloads,
archive media and aRPG delivery deduplication state. The storage API provides
separate guild and authenticated account privacy projections. The global
projection resolves a current Discord dashboard session and checks PoB build
visibility when an account appears as an author. Guild export never reads
global privacy datasets. Export excludes share credentials and unrelated
subjects' identifiers. Webhook erasure removes creator attribution while
preserving the guild's webhook. The global methods and imported reference
readers need route wiring in the integration branch.

## Cutover and erasure

Rehearse on isolated copies. Use a dedicated PostgreSQL import role
for historical writes and keep its write access only through final
verification. Before exposing the target's data erasure workflow,
finish and stop all historical imports, then revoke the importer's
ability to write to that database. A durable PostgreSQL seal rejects
fresh apply attempts after an authenticated global erasure. The presence
of an activated recurring schedule also rejects apply. Activate a worker
only after halting the source scheduler and finishing verification under
the import advisory lock. Revoke the importer before any live writes.

### Network and archive cutover

Import network monitors disabled and preserve the source enable flag,
filters and posting limit. The current #439 Steam worker selects by
game and does not apply the original monitor-specific provider or filter
rules. Do not enable the imported monitors until the consumer respects
those boundaries and the original Discord destination is verified.
Migration 0090 creates the native monitor cursor and seen-key tables.
The round-trip fixture runs the application's migrations before replaying data.

The monitor ledger marks historic items as seen, including pending and
ambiguous deliveries. It never schedules a resend. Original delivery
state and lease timing remain diagnostic facts. Claim tokens and free-form
error text are not copied. Reddit and YouTube sources remain inert.
A Steam source must match the game's App ID. When a historical Steam
identity is not a decimal GID, #439 establishes a fresh publication-free
baseline rather than resuming from the legacy RSS cursor.

Unscoped archive import derives the deadline from original creation time
and the legacy retention task's `archived_messages_days` setting.
A missing or nonpositive value means no time-based expiry in Noctis.
Expired records are left outside the import. The export path requires a
verified session and returns only the account's own body and dates.
Quoted/embedded material and reply or channel references stay outside
this projection. Wire `Storage::expire_noctis_unscoped_archive`
into the retention worker before activation. Export always filters expired
rows even before physical cleanup.

Guild archive replay keeps the author's own message content and resolves replies
only against a retained message in the same guild and channel whose author
matches the recorded source author. The foreign key drops the reference on
original-message deletion. The owner export resolves the original only when the
verified session owns both messages. Embedded bodies, external previews, and
unresolved reply identifiers are excluded. Retained rows keep a reply status
and an embed-presence flag. The CLI reports overlapping counts for unresolved
replies and unverified embeds without reporting identifiers.

Guild message previews use the original `message_cache_days` deadline. The
guild archive sweep uses original message and media deadlines. A media row
expires at the earlier of its own deadline and its parent's deadline. Reader
methods filter expired rows even before the sweep. Guild/account privacy exports
do not include underlying paths or hashes. The owner's separate attachment
read returns the exact bytes as a private download. Storage uses a separate
copy per attachment authorization record, so erasure cannot remove a different
author's copy even when the frozen source files share an inode. Cascades erase
the bytes with the parent record. Erasure seals replay under the ETL lock.

### Frozen media input

When the snapshot contains retained attachments with `stored = 1`, set
`NOCTIS_ARCHIVE_MEDIA_ROOT` to the private, immutable copy of Noctis's
`media` directory and `NOCTIS_ARCHIVE_MEDIA_MANIFEST` to its private
UTF-8 manifest. Record the SHA-256 and length against the frozen source,
before distributing or restoring the copy. The final-copy rehearsal's
`sha256sum` list provides the digest. Record the length from the same
freeze and include both values in the manifest supplied to ETL. Use one
record per file in the form `sha256<TAB>bytes<TAB>./attachments/<id>`,
with a 64-digit hash and byte count in decimal. No header is used. Keep
the directory, manifest and any temporary copies outside Git.

The importer checks file existence, length and SHA-256 before accepting
the PostgreSQL transaction. It records the verified length and digest,
a manifest fingerprint, and the relative entry key. It separately keeps
the Discord-declared byte count. A difference from Discord's declaration
is reported and does not invalidate a matching manifest entry. The check
certifies the frozen copy. Metadata for `stored = 0` keeps no file or
legacy URL. Expired and unreferenced files stay outside the target.
A stored file above 256 MiB or a manifest above 8 MiB blocks replay. The
tool reads at most one attachment at a time. The frozen source must stay
read-only and independent of the target throughout the run.

## Run locally

Apply the application's SQLx migrations through 0083 plus 0085–0086 to an isolated
PostgreSQL database, plus migrations 0096, 0097 and 0111. Set these environment variables for the CLI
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
memory and compares normalized values. PoB share tokens use the same
AEAD primitive with a separate account domain and build-specific binding.
They are restored by the owner path with the configured integration key.
A domain-separated SHA-256 fingerprint supports public link resolution;
a valid token never opens a private build. The CLI reports table names,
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
cargo build --locked --manifest-path tools/noctis-migrator/Cargo.toml --bin noctis-migrator
NOCTIS_FIXTURE_MIGRATOR_BIN=tools/noctis-migrator/target/debug/noctis-migrator \
  cargo test --locked --test noctis_import_round_trip -- --ignored --exact synthetic_mariadb_to_postgres_round_trip
```

Run these commands from the repository root. Set the executable path to the
actual Cargo output if you use a custom target directory. The bot-side test
launches the independently built importer and reads the resulting rows through
the bot storage API. The importer and bot share the credential encryption crate.

In the MariaDB 11.8.10 and PostgreSQL 18.6 rehearsal, the first application
wrote 1,104 rows across 66 direct projections and three M-05 tables, and verified two files. The second application wrote zero
destination rows and retained the webhook and PoB ciphertext. Verification
matched counts and checksums for all 66 projections and checked the three M-05 tables and rejected a
deliberately modified target row. The fixture checks private and public
PoB access, wrong-key rejection, global export and erasure after leaving
all guilds, and durable import sealing. Ten recurring rows are staged.
Two concurrent XP snapshot attempts result in one commit, and a fresh
connection observes the advanced schedule. The [runtime readiness matrix](../../docs/noctis-recurring.md#readiness-matrix)
tracks tested workers and source-specific activation conditions.
