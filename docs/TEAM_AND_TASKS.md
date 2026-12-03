# Rusty Discord Bot — 8-Agent Engineering Team & Noctis Migration Plan

> **Security & Confidentiality:** All branches, PRs, docs, and commits in `abanach-com/rust-discord-bot` must contain **zero secrets, zero credentials, zero VPS hostnames/IPs, zero production Discord IDs, and zero user PII**.

## 1. Team Roster & Ownership Boundaries

To eliminate merge conflicts and enforce clear accountability, every agent owns distinct directories/domains:

| Agent | Model | Role | Owned Paths & Responsibilities |
| --- | --- | --- | --- |
| **RustyBot 01 — Astra Lead Architect** | `GPT-6.2-Astra` (`xhigh`) | **Team Leader & Coordinator** | `docs/`, `tasks/`, `AGENTS.md`, `Cargo.toml`/`rust-toolchain.toml` coordination; GitHub issues/PR reviews, merge sequencing, dependency DAG, worktree hygiene |
| **RustyBot 02 — Rust Core & Lua Runtime Dev** | `GPT-6.2-Sol` (`xhigh`) | **Core Rust & Lua Sandbox** | `src/discord/`, `src/lua/`, `src/scheduler/`, `src/config.rs`, `scripts/install.xml`; prefix `!` bridge, slash command subcommand consolidation (`<= 95` Lua commands), new `LuaAction` variants, SVG→PNG card renderer |
| **RustyBot 03 — DB Schema & MariaDB→PG Migration** | `GPT-6.2-Sol` (`xhigh`) | **PostgreSQL & ETL Engineer** | `migrations/0070+`, `src/storage/`, `src/privacy/mod.rs`, ETL migrator CLI (`tools/noctis-migrator` or workspace crate); `MemoryStore`↔`PostgresStore` parity, AEAD token re-encryption, GDPR registry |
| **RustyBot 04 — PoE, PoB & Crafting Systems Dev** | `GPT-6.2-Sol` (`xhigh`) | **PoE1/PoE2 & PoB Domain** | `scripts/poe_economy/`, `scripts/poe_planner/`, `scripts/memberlinks/`, `src/integrations/providers/poe*`, `src/poe2/`, `src/pob/`; PoE1/2 strict isolation, PoB OAuth/import, hourly sync logic |
| **RustyBot 05 — Community, TempVoice & aRPG Monitors** | `GPT-6.2-Sol` (`xhigh`) | **Community, Voice & Monitors** | `scripts/tempvoice/`, `scripts/logging/`, `scripts/modmail/`, `scripts/custom_commands/`, `scripts/daily_blessing/`, `scripts/community/`, `src/discord/tempvoice.rs`, `src/discord/probot_log.rs`, `src/arpg/` (timeline, Steam live counters, game network monitor) |
| **RustyBot 06 — Web Dashboard, CMS & Portal Dev** | `GPT-6.2-Sol` (`xhigh`) | **Axum Web, CMS & Frontend** | `src/web/`, `web/static/`; dependency-free HTML/CSS/JS views (`textContent` XSS-safe), CMS, Knowledge Wiki, PoB Viewer, PoE2 Crafter/Meta UI, aRPG Timeline UI, `/poedb`/`/poe2db`/`/pob` static mounts |
| **RustyBot 07 — Security, Secret Hygiene & CI Auditor** | `GPT-6.2-Sol` (`xhigh`) | **Security & Secret Audit** | `scripts/check-no-secrets.py`, `SECURITY.md`, `deny.toml`, `.github/workflows/`; pre-PR security reviews, SSRF/hierarchy/ACL verification, secret-leak scanning, `cargo-deny` & `clippy -D warnings` gates |
| **RustyBot 08 — QA, Parity & VPS Cutover Engineer** | `GPT-6.2-Sol` (`xhigh`) | **Testing, Parity & Cutover** | `tests/`, `compose.yaml`, `deploy/` templates; Rust/Lua/JS test suites, MariaDB→PG dry-run parity checks, deployment & rollback automation (no real secrets/IPs in git!) |

---

## 2. Execution Waves & Dependency DAG

```mermaid
flowchart TD
    M01["M-01: Lead Governance & Backlog (Agent 01)"]
    M07["M-07: Secret Hygiene & CI Guardrails (Agent 07)"]
    M02["M-02: Command Router & LuaAction Core (Agent 02)"]
    M03["M-03: PG Schema 0070+ & ETL Migrator (Agent 03)"]
    M05["M-05: TempVoice, ProBot Log, XP/Blessing & aRPG (Agent 05)"]
    M04["M-04: PoE1/2 Economy, PoE2 Crafter & PoB (Agent 04)"]
    M06["M-06: Web Dashboard, CMS, Knowledge & PoB UI (Agent 06)"]
    M08["M-08: Parity Tests & Cutover Rehearsal (Agent 08)"]

    M01 --> M07
    M01 --> M02
    M01 --> M03
    M07 --> M02
    M07 --> M03
    M02 --> M05
    M03 --> M05
    M02 --> M04
    M03 --> M04
    M04 --> M06
    M05 --> M06
    M04 --> M08
    M05 --> M08
    M06 --> M08
```

---

## 3. Git, Worktree & PR Rules

1. **Protected `main`:** Never commit or push directly to `main`. Every change enters through a dedicated branch (`feat/...`, `fix/...`, `docs/...`) and PR.
2. **Shared Target Directory:** On Windows hosts with multiple worktrees, keep `CARGO_TARGET_DIR` pointed to a shared directory outside worktrees and prune merged worktrees after PR merge to avoid multi-gigabyte disk bloat.
3. **Mandatory Pre-Push Checks:**
   ```bash
   python3 scripts/check-no-secrets.py
   cargo fmt --all -- --check
   cargo clippy --locked --all-targets --all-features -- -D warnings
   cargo test --locked --all-features
   node --check web/static/app.js
   ```
4. **PR Handoff Format:** Every agent reports to **RustyBot 01 (Astra)** with: branch/PR link, commit SHA, scope & files changed, migrations added, privacy/security impact, secret-scan result, and exact test output.
