local function command(leaf, description, option)
    return {
        name = "voice_" .. leaf,
        description = description,
        slash_group = "voice",
        slash_subcommand = leaf,
        options = { option },
    }
end

return {
    manifest = {
        id = "tempvoice",
        name = "Noctis Temporary Voice",
        description = "Edit a room tracked by the server's TempVoice service.",
        version = "1.0.0",
        category = "voice",
        commands = {
            command("name", "Rename your current temporary voice room", {
                name = "name", type = "string", description = "Room name",
                required = true, min_length = 1, max_length = 100,
            }),
            command("limit", "Change the capacity of your temporary voice room", {
                name = "limit", type = "integer", description = "Capacity (0 means unlimited)",
                required = true, min_value = 0, max_value = 99,
            }),
        },
    },
    on_command = function(name, ctx)
        local operation = { op = "edit_owned" }
        if name == "voice_name" then
            operation.name = ctx.options.name
        elseif name == "voice_limit" then
            operation.user_limit = ctx.options.limit
        else
            return {}
        end
        return { { type = "temp_voice", operation = operation } }
    end,
}
