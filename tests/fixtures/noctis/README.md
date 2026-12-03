# Noctis parity fixtures

All rows and identifiers are synthetic. The largest IDs exercise the unsigned
64-bit range above PostgreSQL's signed bigint limit.

| Scenario | Wave 1 coverage |
| --- | --- |
| Current text XP award and cooldown | Executable against MemoryStore and PostgreSQL 18.6 using the same fixture and assertions. The PostgreSQL test checks that both IDs persist exactly as TEXT. |
| Legacy commands and command-policy parity | Pending integration of the prefix bridge and inventory of the 143 legacy workflows. Compare command mapping, permission denial and response behavior. |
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
