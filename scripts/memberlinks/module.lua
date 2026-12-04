local function reply(content)
    return { { type = "reply", content = content, ephemeral = true } }
end

return {
    manifest = {
        id = "memberlinks",
        name = "PoE Member Links",
        version = "1.0.0",
        description = "Manage your Path of Exile and poe.ninja profiles in this server.",
        category = "games",
        default_enabled = false,
        commands = {{
            name = "poe_links",
            description = "Manage your own Path of Exile and poe.ninja profiles",
            slash_group = "poe",
            slash_subcommand = "links",
            options = {
                { type = "string", name = "operation", description = "List, set or remove a profile",
                    choices = {
                        { name = "List", value = "list" },
                        { name = "Set", value = "set" },
                        { name = "Remove", value = "remove" },
                    } },
                { type = "string", name = "provider", description = "Profile provider",
                    choices = {
                        { name = "Path of Exile account", value = "poe_account" },
                        { name = "poe.ninja profile", value = "poe_ninja" },
                    } },
                { type = "string", name = "value", description = "Account name or HTTPS poe.ninja profile URL",
                    min_length = 1, max_length = 400 },
            },
        }},
    },
    on_command = function(name, ctx)
        if name ~= "poe_links" or not ctx.guild_id then return {} end
        local options = ctx.options or {}
        for key in pairs(options) do
            if key ~= "operation" and key ~= "provider" and key ~= "value" then
                return reply("You can only manage your own profiles.")
            end
        end
        local operation = options.operation or "list"
        local provider, value = options.provider, options.value
        if not (
            (operation == "list" and not provider and not value) or
            (operation == "set" and provider and value) or
            (operation == "remove" and provider and not value)
        ) then
            return reply("Use list, set with a provider and value, or remove with a provider. You can only manage your own profiles.")
        end
        return { { type = "member_links", operation = { op = operation, provider = provider, value = value } } }
    end,
}
