# M-04: PoE 1/2 Economy, MemberLinks, PoE2 Crafting & PoB Planner

- **Owner:** RustyBot 04 — PoE, PoB & Crafting Systems Dev (`GPT-6.2-Sol`)
- **Wave:** Wave 3 (Depends on M-02, M-03)
- **Owned Files:** `scripts/poe_economy/`, `scripts/poe_planner/`, `scripts/memberlinks/`, `src/poe2/`, `src/pob/`, `src/integrations/providers/gaming_hub.rs`

## Mission
Migrate Noctis's full Path of Exile 1 & 2 toolset into clean Rust host services + sandboxed Lua modules with strict PoE1 vs. PoE2 isolation.

## Deliverables
1. **PoE 1 & 2 Economy (`poe_economy`):**
   - `poe.ninja` poller behind SSRF allowlist + bounded cache.
   - `/poe price`, `/poe trend`, `/poe league` (and `!price`, `!trend`, `!league` aliases), `/poe wts`, `/poe wtb` trade board, and `/poe watchlist` background price threshold alerts.
2. **Member Links (`memberlinks`):**
   - Self-service PoE account & `poe.ninja` profile linking (`/poe links` / `!links`), backed by `linked_accounts` / `member_links`.
3. **PoE2 Crafting Engine & Meta (`src/poe2/`):**
   - Port mod/affix/tier/exclusion/omen/trade-stat queries, crafting step simulator, craft optimizer, meta builds/history/assay/dispensary/quiz endpoints, and admin reseed controls.
4. **Path of Building Planner (`src/pob/`, `scripts/poe_planner/`):**
   - Port `/poe pob` (`!pob`), build CRUD, versioning, forks, proposals, comments, reactions, and storage quotas.
   - Implement PoE OAuth2 + encrypted token storage (`CredentialCrypto`) and optional POESESSID import strictly over HTTPS with zero secret logging.
   - Integrate PoB web static runtime mounting (`POB_STATIC_DIR`) and update check automation.
