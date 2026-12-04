# Noctis parity fixtures

All rows and identifiers are synthetic. The largest IDs exercise the unsigned
64-bit range above PostgreSQL's signed bigint limit.

| Scenario | Wave 1 coverage |
| --- | --- |
| Current text XP award and cooldown | Executable against MemoryStore and PostgreSQL 18.6 using the same fixture and assertions. The PostgreSQL test checks that both IDs persist exactly as TEXT. |
| Legacy command parity | See [the command inventory and behavior checks](#command-inventory-at-integration-32abafb) for the current scope. |
| TempVoice, ProBot diffs, Daily Blessing and card rendering | Pending implementation. Cover lifecycle and ownership, missing audit snapshots, schedule/deduplication and image output. |
| Voice XP, rewards, affinity and wallet/bank | Pending implementation. Cover accumulation, tier changes and atomic transfer behavior in both stores. |
| PoE1/2 economy/watchlists, PoE2 crafting and PoB | Pending implementation. Cover game and league isolation, deterministic crafting and PoB CRUD/import per store. |
| aRPG and Steam monitors | Pending implementation. Cover sampling, deduplication and retention per store. |
| CMS, Knowledge Wiki and PoEDB | Pending implementation. Cover route authorization, public visibility and asset paths. |
| MariaDB to PostgreSQL ETL | Pending the migrator. Seed a disposable MariaDB instance from the synthetic member XP row, then exercise dry-run, migration and rerun. Check counts, numeric aggregates, TEXT IDs, JSONB, AEAD migration and GDPR export/erasure as each fixture is added. |

## Pending M-02 host integration checks

Use the M-02 manifest fields `slash_group`, `slash_subcommand` and
`prefix_aliases` when adding the command fixtures. Exercise prefix commands
with `/policy prefix enabled:true` in one test guild, and verify that the
setting stays guild-scoped. Assert that the slash route and each prefix alias
use the same manifest command name and module ID for policy and rate limits.

When the feature packages are ready, exercise `temp_voice` through the
TempVoice lifecycle, `log_embed` through the `probot_channels` routing map,
`modmail` through the staff channel and private thread with `modmail_dm`,
and `render_card` through the interactive card workflow. Compare authorization,
routing and the rendered PNG with synthetic expectations in a test guild.

## Run the storage baselines

Run the MemoryStore baseline.

```sh
cargo test --locked --test noctis_parity
```

For the PostgreSQL baseline, set `NOCTIS_PARITY_DATABASE_URL` to the DSN of
a disposable database named `noctis_parity` on PostgreSQL 18.6 at `127.0.0.1`,
then run the PostgreSQL baseline.

```sh
cargo test --locked --test noctis_parity -- --ignored
```

The database test applies the application's migrations and writes a uniquely
scoped fixture row. Discard the test database after the run. The JSON file
`mariadb_member_xp.json` gives the first expected source row for the future
ETL suite. Its decimal strings model MariaDB's unsigned ID columns at
the fixture boundary.

## Command inventory at integration `32abafb`

[The migration catalog](../../../docs/LUA_API.md#noctis-migration-coverage)
is the available source record. Its package table, integrated in `4d4beea`,
attributes 143 distinct names in 27 packages to `bot.command` and `rev:command`
under Noctis `data/scripts`. The C++ table contributes 10 distinct, disjoint
names from `src/bot/noctis_bot.cpp`. `slashsync` adds the slash surface for the
already-listed `ping` (Lua), `tasks` (Lua), and `status` (C++). Guild-specific
trigger names depend on database contents. The underlying Noctis checkout and
its revision were unavailable for an independent recount or handler replay.

Count each source name once, including separately registered aliases. The 21
same-name roots in the original comparison describe the base registry. They do
not measure compatibility on the integration revision. Reproduce the per-name
comparison with the bundled manifests and the named host prefix translations:

```sh
cargo test --locked --test noctis_command_inventory -- --nocapture
cargo test --locked --test discord_isolation_and_hierarchy noctis
cargo test --locked --lib discord::prefix::tests
```

The first command prints all 153 source names with their package and target
candidates. `name` means a manifest handler name, `slash-root` means an exposed
root or namespace, and `alias` means a manifest prefix alias. An empty field
means none of these matches and no explicit host translation was found. Other
workflows can cover parts of a source command under a different spelling. For
example, `deposit` and `withdraw` are branches of `/bank`. The target `/links`
serves guild links, and `/coinflip` is a free game. Same-name matches still
require a behavior comparison against the legacy contract.

| Source names | Tested RustyBot inputs and canonical routes | Assertions |
| --- | --- | --- |
| Lua `core/ping`, `core/echo`, `admin/whoami` | `!ping` and `/ping` → `core/ping`; `!echo` and `/legacy echo` → `noctis_compat/echo`; `!whoami` and `/legacy whoami` → `noctis_compat/whoami` | Simulated Discord delivery with mentions disabled. Echo is public. Ping and Whoami reach the invoker by DM for prefix and privately on slash. |
| Lua `poe_economy/poehelp`, `poe_economy/poeinfo` | `!poehelp`, `!poeinfo`, `/poe help` → `poe_economy/poe_help` | Two source names reach one target command and the same private reply. |
| Lua `poe_economy/wts`, `poe_economy/wtb` | `!wts` and `/poe wts` → `poe_economy/poe_wts`; `!wtb` and `/poe wtb` → `poe_economy/poe_wtb` | Four offers at the configured Discord destination with mentions disabled. One canonical WTS rule blocks both transports. A foreign destination receives no offer. |
| Lua `scheduler/remindme` | `!remindme <seconds> <message>` and `/remind` → `scheduler/remind` | Two pending reminders with the intended delay, recipient, channel and mention setting in MemoryStore. An invalid delay and the canonical denial create no reminders. Scheduled dispatch is outside this case. |
| C++ `help`, `scripts` | `!help` and `/legacy help` → `noctis_compat/legacy_help`; `!scripts` and `/legacy scripts` → `noctis_compat/scripts` | Private catalog results, including the module filter and enabled status. Target `/help` belongs to the help-forum feature. |
| Lua `poe_economy/{price,trend,league}`, `poe_planner/pob`, `tempvoice/voice`, `modmail/modmail` | `/poe price`, `/poe trend`, `/poe league`, `/poe pob`, `/voice name`, `/voice limit`, `/modmail setup`, `/modmail reply`, `/modmail close` and their tested prefix inputs | Existing prefix unit tests compare parsed values and emitted Lua actions. Live market data, imported build visibility, Discord room updates and Modmail access/delivery still require command-to-effect replay. |
| Lua `tickets/{ticket,claim,close}` | `/ticket open`, `/ticket claim`, `/ticket close` and their tested prefix inputs → `tickets/ticket` | Existing prefix unit tests verify branch and options. Imported support roles, legacy routing and ticket state effects need a separate comparison. |

For the remaining Lua names, the per-name report supplies lookup evidence
and the catalog's package notes identify the required legacy inputs and
workflows. Priority differences include wallet wagers and economy aliases,
identity-link management, the `watchlist` Discord adapter and delivery, player
card command registration, staffing and policy translation, the full TempVoice
and Modmail branches, and case and ticket administration. For the other eight C++ names, Discord `status` and `metrics`
and the six owner-only script load, reload and unload names still need a
mapped Discord or operator workflow with matching authorization. The suite
uses generated Discord requests and synthetic rows only. Live Discord,
legacy command responses, guild configuration and archive import remain
outside this verification.

## Additional command replays

The integration of #451 and #452 adds the following tests beyond the `32abafb` baseline:

| Source names | Test | Observable behavior |
| --- | --- | --- |
| C++ `reloadscripts`, `reloadlua` | `discord_reload_aliases_enforce_guild_policy_and_application_ownership` | The application owner can reload the installed scripts. Both prefixes share the same command policy. A guild owner without application ownership gets a private denial. |
| Lua `links` | `discord_memberlinks_self_service_and_denials_preserve_server_links` | Self-service profile operations respond privately. A user cannot replace a protected identity or edit another member’s profile. The public server links command remains available. |
| Lua `watchlist` | `discord_watchlist_transitions_deliver_once_to_current_members` | The worker checks membership and sends a private alert on a price threshold crossing. Retrying an uncertain delivery does not repeat the message. Set `DATABASE_URL` to an isolated loopback PostgreSQL instance to execute the database path. |

These tests exercise RustyBot using synthetic Discord requests. Comparison of the original Noctis handlers still requires the source behavior, including the legacy arguments and responses.

## Import and exercise the M-05 consumers

From the repository, run:

```sh
bash tests/noctis-m05-import-consumers.sh
```

The runner needs Cargo, Python 3, OpenSSL and a local Docker daemon at
`/var/run/docker.sock`. It builds the standalone importer from this checkout
and provisions disposable MariaDB 11.8.10 and PostgreSQL 18.6 containers on
dynamic `127.0.0.1` ports. It generates fixture credentials and archive files
and cleans up the containers on exit. Each run starts with empty databases.

The Rust fixture seeds the existing synthetic source and completes only the
known deferred fixture rows. It runs the importer with `--dry-run`, `--apply`,
`--apply` and `--verify`, expects 1,104 initial writes and zero on repeat outside
the audit, and verifies the imported monitor, history and room counts. It
leaves imported monitors staged until the M-05 tests opt in.

The four existing M-05 tests then share that target. The Steam news test
checks a silent first read, distinct filters and destinations for two guilds,
and no duplicate delivery after restart and expiry of the posting limit.
The counter test races two panel replacements and checks the stored receipt.
TempVoice checks the imported room's guild-scoped ownership change and repair
queue. A separate local Discord fixture exercises the transfer selector,
permission repair and panel retry, including refusal on the other guild. The
import steps finish before runtime changes ownership and delivery state.

## Imported XP schedule operator handoff

The existing round trip exercises the operator CLI on the imported
`member_xp_snapshot` schedule. Cargo builds `rusty-discord-bot` for the test.
The CLI subprocesses run with an isolated environment and the same loopback
PostgreSQL database as the importer. Execution uses the same storage worker
with a fixed test clock. It verifies the imported deadline, required operator
attestation, paused state across a reconnect, renewed retry budget, and one
snapshot and deadline advancement even with two workers and a fresh connection.

Use disposable MariaDB 11.8.10 and PostgreSQL 18.6 instances on numeric
loopback ports. Set `NOCTIS_FIXTURE_MYSQL_URL` and `NOCTIS_FIXTURE_POSTGRES_URL`
to their `m03_fixture` databases. Build `noctis-migrator` from
`tools/noctis-migrator/Cargo.toml` and set `NOCTIS_FIXTURE_MIGRATOR_BIN` to the
resulting executable. The test creates a fresh database on each server and
loads its own synthetic source rows. Run and then discard both instances:

```sh
cargo test --locked --test noctis_import_round_trip -- \
  --ignored --exact synthetic_mariadb_to_postgres_round_trip
```
