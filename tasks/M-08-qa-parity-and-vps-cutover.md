# M-08: End-to-End Parity Tests, ETL Rehearsal & VPS Cutover Runbook

- **Owner:** RustyBot 08 — QA, Parity & VPS Cutover Engineer (`GPT-6.2-Sol`)
- **Wave:** Wave 4 (Final Verification & Deployment Readiness)
- **Owned Files:** `tests/`, `compose.yaml`, `deploy/` (parameterized templates only, zero real secrets/IPs)

## Mission
Prove feature & database parity between legacy Noctis and `rusty-discord-bot` and prepare an atomic, zero-data-loss, low-disk-footprint VPS cutover and rollback procedure.

## Deliverables
1. **Automated Parity Test Suites (`tests/`):**
   - Integration tests covering TempVoice, ProBot logging diffs, Daily Blessing & `!card`, XP/Voice/Rewards, PoE1/2 economy/watchlist, PoE2 crafter, PoB CRUD/import, aRPG/Steam monitors, and CMS/Knowledge routes across both `MemoryStore` and `PostgresStore`.
   - ETL round-trip tests validating MariaDB fixture → PostgreSQL 18.6 import (`TEXT` snowflakes, encrypted secrets, GDPR export/delete).
2. **VPS Deployment Templates (`deploy/`):**
   - Parameterized systemd unit / Docker Compose overrides storing PostgreSQL data (`PGDATA`), media archive (`MEDIA_ARCHIVE_DIR`), and PoB/PoEDB assets on the large data partition (respecting `/` disk constraints).
   - Parameterized Nginx reverse-proxy template (TLS, trusted proxy `X-Forwarded-For`, SSE buffering off, WebSocket upgrade, `SESSION_COOKIE_SECURE=true`).
   - Ported hourly timers for PoB release updates and PoE knowledge sync + nightly `pg_dump` backup & `/health/ready` probe.
3. **Cutover & Rollback Checklist:** Step-by-step zero-surprise cutover procedure tested via dry-run before switching live Discord traffic.
