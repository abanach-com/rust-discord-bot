return {
    manifest = {
        id = "noctis_compat",
        name = "Noctis Core Commands",
        description = "Basic Discord commands carried over from Noctis.",
        version = "1.0.0",
        category = "platform",
        commands = {
            {
                name = "legacy_help",
                description = "List commands by page number or module",
                slash_group = "legacy",
                slash_subcommand = "help",
                options = {
                    { name = "selection", type = "string", description = "Page number or module",
                        min_length = 1, max_length = 64 },
                },
            },
            {
                name = "scripts",
                description = "List installed Lua modules and their guild status",
                slash_group = "legacy",
            },
            {
                name = "echo",
                description = "Repeat text with mentions disabled",
                slash_group = "legacy",
                options = {
                    { name = "text", type = "string", description = "Text to repeat",
                        required = true, min_length = 1, max_length = 1800 },
                },
            },
            {
                name = "whoami",
                description = "Show your Discord user, server and channel identifiers",
                slash_group = "legacy",
            },
        },
    },
    on_command = function(name, ctx)
        if name == "legacy_help" then
            return { { type = "noctis_catalog", operation = { op = "help", selection = ctx.options.selection } } }
        end
        if name == "scripts" then
            return { { type = "noctis_catalog", operation = { op = "scripts" } } }
        end
        if name == "echo" then
            return { { type = "reply", content = ctx.options.text, ephemeral = false } }
        end
        if name == "whoami" then
            local display = rustybot.escape_mentions(ctx.user_name)
            local content = ("%s (user %s)\nServer %s, channel %s"):format(
                display, ctx.user_id, ctx.guild_id, ctx.channel_id
            )
            return { { type = "reply", content = content, ephemeral = true } }
        end
        return {}
    end,
}
