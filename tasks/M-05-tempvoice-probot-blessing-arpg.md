# M-05: TempVoice, ProBot Logging, XP/Blessing, Community & aRPG/Steam Monitors

- **Owner:** RustyBot 05 — Community, TempVoice & aRPG Monitors (`GPT-6.2-Sol`)
- **Wave:** Wave 2–3 (Depends on M-02, M-03)
- **Owned Files:** `scripts/tempvoice/`, `scripts/logging/`, `scripts/modmail/`, `scripts/custom_commands/`, `scripts/daily_blessing/`, `scripts/community/`, `src/discord/tempvoice.rs`, `src/discord/probot_log.rs`, `src/arpg/`

## Mission
Achieve 100% feature parity for Noctis's Discord community mechanics, voice automation, ProBot logging, and live aRPG/Steam monitors.

## Deliverables
1. **TempVoice Suite:** Creators, waiting room, saved per-user channel profiles (`temp_voice_user_profiles`), interactive control panel buttons, owner native admin permissions, staff role scopes, ACL reconciliation worker, and idle cleanup.
2. **ProBot-Style Multi-Channel Logging + Archive:** Separate configurable channels for member, voice, role, message, and server events backed by `logging_*_state` diff snapshots, plus bounded message/attachment archiving.
3. **Leveling, Voice XP, Affinity & Wallet/Bank Economy:** Text + voice XP (`voice_xp_per_minute`), daily XP snapshots, `level_rewards` (`remove_previous`), `xp_events` multipliers, `voice_affinity` tracking, wallet + bank (`daily`, `work`, `rob`, `coinflip`, `pay`), and `!rep`/`!reptop`/`!rephistory`.
4. **Community Polish Suites:**
   - **Daily Blessing:** Scheduled daily post (configurable HH:MM, default 21:37) selecting enabled messages and recipient affinity + `!card` SVG→PNG player card.
   - **Carry/LFG (`!lfg`), Welcome Recruitment Prompts** (PoE1 / PoE2 / Hero Siege), **DM Modmail**, **Custom Commands** (`exact`/`contains`), and **Community Hub** (`!noctis`, `!games`, `!squads`, `!events`).
5. **aRPG Timeline, Steam & Network Monitors:** Port `arpg_games`, `arpg_seasons`, live Steam player count channel renamer & panels (`PoE 1`, `PoE 2`, `Hero Siege`), and `arpg_network_monitors` feed deduplication & posting.
