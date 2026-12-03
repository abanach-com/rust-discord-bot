-- Source evidence stays immutable. The cutover operator binds each
-- community occurrence to exactly one verified guild.
ALTER TABLE public.noctis_recurring_runtime
    ADD COLUMN scope_guild_id TEXT CHECK (
        scope_guild_id IS NULL OR (
            scope_guild_id ~ '^[1-9][0-9]{0,19}$' AND job_kind IN (
                'daily_blessing', 'tempvoice_cleanup', 'voice_affinity_tick', 'voice_xp_tick'
            )
        )
    );

-- Confirm an ambiguous delivery only under the Discord application that sent it.
ALTER TABLE public.noctis_blessing_pending_delivery
    ADD COLUMN bot_user_id TEXT CHECK (bot_user_id ~ '^[1-9][0-9]{0,19}$');
