local function staff_command(leaf, description, options)
    return {
        name = "modmail_" .. leaf,
        description = description,
        slash_group = "modmail",
        slash_subcommand = leaf,
        default_member_permissions = "8",
        options = options or {},
    }
end

return {
    manifest = {
        id = "modmail",
        name = "Noctis Modmail",
        description = "Private server inbox for explicitly addressed direct messages.",
        version = "1.0.0",
        category = "support",
        commands = {
            staff_command("setup", "Enable the inbox in a private staff channel", {
                { name = "channel", type = "channel", description = "Private staff text channel", required = true },
            }),
            staff_command("reply", "Reply from inside the current Modmail case", {
                { name = "message", type = "string", description = "Reply text", required = true, min_length = 1, max_length = 1500 },
            }),
            staff_command("close", "Close the current Modmail case"),
        },
        events = { "modmail_dm" },
        config_schema = {
            type = "object",
            properties = {
                staff_channel_id = { type = "string", pattern = "^[1-9][0-9]{0,19}$" },
            },
        },
    },
    on_command = function(name, ctx)
        local operation
        if name == "modmail_setup" then
            operation = { op = "setup", staff_channel_id = ctx.options.channel }
        elseif name == "modmail_reply" then
            operation = { op = "reply", content = ctx.options.message }
        elseif name == "modmail_close" then
            operation = { op = "close" }
        else
            return {}
        end
        return { { type = "modmail", operation = operation } }
    end,
    on_event = function(name, ctx)
        if name == "modmail_dm" and (ctx.data.op == "open" or ctx.data.op == "relay") then
            return { { type = "modmail", operation = ctx.data } }
        end
        return {}
    end,
}
