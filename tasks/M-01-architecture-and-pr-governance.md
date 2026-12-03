# M-01: Lead Architecture, Issue Backlog & PR Governance

- **Owner:** RustyBot 01 — Astra Lead Architect (`GPT-6.2-Astra`)
- **Wave:** Wave 1 (Orchestrator)
- **Scope:** `docs/`, `tasks/`, `AGENTS.md`, `Cargo.toml` / `Cargo.lock` coordination, GitHub Issues & PRs

## Mission
Coordinate the 8-agent engineering team migrating all features and database state from the legacy Noctis C++/Lua/MariaDB bot into `rusty-discord-bot`, keeping strict parity with [`AGENTS.md`](../AGENTS.md) and [`docs/SECURITY.md`](../docs/SECURITY.md).

## Immediate Deliverables
1. Audit open issues in `abanach-com/rust-discord-bot` (`#404`, `#410`–`#413`, `#416`) alongside the new Noctis migration tracks (`M-02`–`M-08`), and create structured GitHub Issues or tracking plan without disclosing any VPS credentials, IPs, or production Discord IDs.
2. Assign clean worktrees (`F:\GitHub\rust-discord-bot-worktrees\<branch>`) and non-overlapping feature branches for Agents 02–08 (`CARGO_TARGET_DIR` shared to avoid disk bloat).
3. Review every PR for:
   - Rust host trust boundary (no raw SQL/HTTP/FS/tokens in Lua)
   - Snowflakes as `String`/`TEXT`
   - `PRIVACY_DATASETS` completeness + `MemoryStore`/`PostgresStore` parity
   - `python3 scripts/check-no-secrets.py` pass + zero PII/secrets
   - CI gates (`check-latest-rust.sh`, `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test --all-features`, `cargo-deny`).

## Open issues reviewed on 2026-12-02

| Issue | Area | Evidence needed to close |
| --- | --- | --- |
| [#404](https://github.com/abanach-com/rust-discord-bot/issues/404) | Marketplace storage | Stored input respects the same byte or character bounds used during validation in both stores. |
| [#410](https://github.com/abanach-com/rust-discord-bot/issues/410) | Dashboard settings form | Saving and reopening shop items and achievement badges preserves JSON arrays. Invalid input leaves the saved settings intact. |
| [#411](https://github.com/abanach-com/rust-discord-bot/issues/411) | Marketplace release history | List reads and publication growth have enforced bounds. Existing installations can still resolve their pinned releases. |
| [#412](https://github.com/abanach-com/rust-discord-bot/issues/412) | Lua manifest loader | The host bounds table traversal before deserializing a configuration schema. Ordinary shared tables retain their supported behavior. |
| [#413](https://github.com/abanach-com/rust-discord-bot/issues/413) | Audit index | Each finding links to a reviewed fix or a documented outstanding decision. |
| [#416](https://github.com/abanach-com/rust-discord-bot/issues/416) | Voice dependencies | Check the resolved all-features dependency graph and the voice build when a compatible upstream fix is available. |

## Combined review on 2026-12-03

At `073f8b1`, [PR #432](https://github.com/abanach-com/rust-discord-bot/pull/432)
includes #424 through #431 and #434 through #439. The release binary and
container built successfully. The application suite passed 618 tests on
PostgreSQL 18.6, and the isolated Discord, PoB and XP step passed 12 more.
[Integration CI](https://github.com/abanach-com/rust-discord-bot/actions/runs/47139258263)

| Area | Evidence on the integration branch | Still required for cutover |
| --- | --- | --- |
| Discord and dashboard | The league fallback regression exercises the HTTP route with its provider disabled. The dashboard form regression runs alongside the new portal. | Verify the command and administration paths against the legacy catalog and run the Discord staging smoke tests. |
| Database | The importer checks an inventory of 162 source tables. The combined fixture verified 54 direct mappings, wrote 1,083 rows on the first pass and zero on replay. | The reviewed snapshot still has 28 unmapped populated tables and a guild-scoped archive to reconcile. Recheck the [coverage matrix](../tools/noctis-migrator/source-coverage.csv) against the frozen source. |
| Recurring tasks | The importer stages ten schedules. The XP snapshot fixture exercises a concurrent claim and a restart. | Verify execution and restart behavior for the other nine tasks before transferring ownership. See [schedule handoff](../tools/noctis-migrator/ACTIVE-HANDOFF.md). |
| Erasure and recovery | The disposable PostgreSQL rehearsal terminates two connected importer sessions, blocks historical retries and replays erasures twice after restore. | Verify the actual target role, restore the production backup privately and reconcile final writes and erasures before either service takes traffic. See the [cutover procedure](../deploy/README.md#cutover-and-rollback). |
| Dependencies | The updated URL parser passes the audit. The all-feature audit reports RUSTSEC-2026-0620 in the voice dependency chain. | Resolve [#416](https://github.com/abanach-com/rust-discord-bot/issues/416) before merging or deploying. |
