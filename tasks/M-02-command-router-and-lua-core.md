# M-02: Command Router, Prefix Bridge & LuaAction Core Extensions

- **Owner:** RustyBot 02 — Rust Core & Lua Runtime Dev (`GPT-6.2-Sol`)
- **Wave:** Wave 1 (Core Runtime)
- **Owned Files:** `src/discord/`, `src/lua/`, `src/scheduler/`, `src/config.rs`, `scripts/install.xml`

## Mission
Prepare the Rust + Lua 5.4 host runtime to support all 143 legacy Noctis commands safely within Discord's 100-command limit (`MAX_LUA_COMMANDS = 95`) and Noctis's missing host capabilities without violating the Lua sandbox boundary.

## Deliverables
1. **Slash Subcommand Consolidation + Optional `!` Prefix Router:**
   - Support guild-configurable prefix commands (`!` compatibility mode) routed through `CommandPolicyEngine` and rate limiters into the exact same sandboxed Lua `on_command` + `LuaAction` pipeline as slash commands.
   - Map legacy top-level Noctis commands into consolidated slash command groups (e.g. `/poe`, `/voice`, `/lfg`, `/rep`, `/blessing`, `/arpg`, `/modmail`, `/customcmd`) keeping `MAX_LUA_COMMANDS <= 95`.
2. **Typed `LuaAction` Extensions (`src/lua/model.rs`, `src/discord/executor.rs`):**
   - TempVoice host actions (create/edit/delete voice channel, move/disconnect member, permission overwrites with hierarchy + guild tenancy validation).
   - ProBot-compatible rich embed & multi-channel log dispatch actions (with `escape_mentions`).
   - Safe DM Modmail relay & thread creation actions.
   - Safe host-side SVG-to-PNG card rendering action (`!card`, `!daily` blessing cards) without shell execution.
3. **Tests & Docs:** Update `docs/LUA_API.md` and add unit/integration tests for every new action and permission guard.
