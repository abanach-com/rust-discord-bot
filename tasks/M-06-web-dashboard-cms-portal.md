# M-06: Web Dashboard, Wygnańcy.GG CMS, Knowledge Wiki & PoEDB/PoB Views

- **Owner:** RustyBot 06 — Web Dashboard, CMS & Portal Dev (`GPT-6.2-Sol`)
- **Wave:** Wave 4 (Depends on M-04, M-05)
- **Owned Files:** `src/web/`, `web/static/`

## Mission
Extend `rusty-discord-bot`'s dependency-free Axum + vanilla JS/CSS dashboard (`src/web/`, `web/static/`) to cover all public and admin web routes and UI views served by Noctis.

## Deliverables
1. **Public & Admin API Routes (`src/web/`):**
   - aRPG Timeline public/admin/v1 routes + `/api/public/arpg/calendar.ics` + OpenAPI spec.
   - PoE2 Crafting/Meta/Economy routes (`/api/public/poe2/*`, `/api/admin/poe2/*`).
   - PoB Builds, Versions, Proposals, OAuth import & PoB static `/pob/` mount (`POB_STATIC_DIR`).
   - Knowledge Wiki public/editor/admin sync-proposal routes + `/poedb/` & `/poe2db/` static mounts (`POEDB_STATIC_DIR`).
   - WordPress-style CMS routes (`cms_site_settings`, `cms_game_pages`, `cms_posts`, `cms_taxonomies`, `cms_menus`, `cms_media`), Discord CMS templates, Levels/Tiers/Voice Affinity admin, and Daily Blessing CRUD + trigger routes.
2. **Frontend Views (`web/static/`):**
   - Preserve `docs/DEVELOPMENT.md` rules: zero Node build requirement, `textContent` instead of `innerHTML` for untrusted data, CSRF headers on all writes, manageable-guild selector filtering.
   - Ensure `node --check web/static/app.js` and `node --test tests/guild_switching.test.js` pass cleanly.
3. **Security Parity:** Every guild admin route must enforce `ensure_guild_access`, `verify_csrf`, bounded pagination, and zero token leakage.
