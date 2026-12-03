# M-07: Security Audit, Secret Hygiene & CI Guardrails

- **Owner:** RustyBot 07 — Security, Secret Hygiene & CI Auditor (`GPT-6.2-Sol`)
- **Wave:** Wave 1 & Continuous Gate
- **Owned Files:** `scripts/check-no-secrets.py`, `SECURITY.md`, `deny.toml`, `.github/workflows/`

## Mission
Enforce absolute GitHub secret hygiene and defense-in-depth security invariants across all Noctis migration waves and PRs.

## Deliverables
1. **Secret & PII Hygiene Enforcement:**
   - Integrate `python3 scripts/check-no-secrets.py` into `.github/workflows/ci.yml` and expand patterns to catch accidental VPS IPs/hostnames, SSH private keys, DB passwords, Discord tokens, `POESESSID`, OAuth secrets, and production SQL dumps.
   - Audit every branch/PR before Astra merges it.
2. **Migration Security Audits:**
   - Verify NO legacy `db.exec(raw_sql)` or unrestricted `http.request` survives in migrated Lua modules.
   - Verify migrated PoE OAuth tokens, POESESSID, and webhook tokens use `CredentialCrypto` AES-256-GCM encryption at rest with strict startup preflight.
   - Verify TempVoice and Welcome autoroles enforce bot + actor role hierarchy and reject privileged/managed roles.
   - Verify SVG→PNG rendering and media uploads enforce strict size limits, path confinement, and non-shell execution.
3. **Dependency & Supply-Chain Audit:** Track open dependency issues (e.g. `#416` Chrono/Songbird path) and ensure `cargo-deny` + `cargo clippy -- -D warnings` stay green.
