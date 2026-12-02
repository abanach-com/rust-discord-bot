# M-03: PostgreSQL Schema 0070+ & MariaDB → PostgreSQL ETL Migrator

- **Owner:** RustyBot 03 — DB Schema & MariaDB→PG Migration (`GPT-6.2-Sol`)
- **Wave:** Wave 1 (Database & ETL)
- **Owned Files:** `migrations/0070+`, `src/storage/`, `src/privacy/mod.rs`, `tools/noctis-migrator/` (or workspace crate)

## Mission
Design forward-only PostgreSQL 18.6 migrations covering all missing Noctis tables and build an idempotent, verified MariaDB → PostgreSQL ETL migrator.

## Deliverables
1. **Forward-Only Migrations (`migrations/0070_*.sql` – `0077_*.sql`):**
   - Cover all Noctis domains per [`docs/NOCTIS_DB_MIGRATION_MAP.md`](../docs/NOCTIS_DB_MIGRATION_MAP.md): Logging state & archive, TempVoice & voice affinity, leveling XP history/rewards/events & bank economy, Daily Blessing & LFG/Community Hub, PoE1/2 economy & PoB planner, PoE2 crafting & meta, aRPG timeline & Steam monitors, CMS & Knowledge Wiki.
   - Enforce `TEXT` for all Discord IDs, `TIMESTAMPTZ` for timestamps, `JSONB` for JSON columns, and explicit retention/pagination indexes.
2. **Privacy & Storage Parity:**
   - Register every user-scoped table in `src/privacy/mod.rs` (`PRIVACY_DATASETS`) so `privacy_dataset_registry_suite.rs` passes.
   - Maintain full parity between `PostgresStore` and `MemoryStore`.
3. **Idempotent ETL Migrator (`--dry-run` + `--verify`):**
   - Reads `SOURCE_MYSQL_URL` and `TARGET_DATABASE_URL` from environment variables only (never hardcoded, never logged).
   - Casts all Discord snowflakes (`BIGINT UNSIGNED`) to `TEXT`, validates JSON payloads, skips stale `discord_gateway_events` / completed `scheduled_tasks` bloat, re-encrypts OAuth/webhook tokens with `CredentialCrypto`, and verifies source vs. target row counts and aggregate checksums.
