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
