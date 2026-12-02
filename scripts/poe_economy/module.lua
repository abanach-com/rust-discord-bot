local function trade_command(action, description)
    return {
        name = "poe_" .. action,
        description = description,
        slash_group = "poe",
        slash_subcommand = action,
        prefix_aliases = { action },
        integration_types = { "guild" },
        contexts = { "guild" },
        options = {
            {
                type = "string", name = "game", description = "Game", required = true,
                choices = {
                    { name = "Path of Exile 1", value = "poe1" },
                    { name = "Path of Exile 2", value = "poe2" },
                },
            },
            {
                type = "string", name = "item", description = "Item or currency", required = true,
                min_length = 1, max_length = 120,
            },
            {
                type = "string", name = "price", description = "Asking or offered price", required = true,
                min_length = 1, max_length = 60,
            },
        },
    }
end

local function clean(value, max_length)
    if type(value) ~= "string" then return nil end
    local cleaned = value:gsub("[%c]", " "):match("^%s*(.-)%s*$")
    if cleaned == "" or #cleaned > max_length then return nil end
    return (cleaned:gsub("([\\%*_%~<>|\096%[%]@])", "\\%1"))
end

local function reply(content, ephemeral)
    return { type = "reply", content = content, ephemeral = ephemeral }
end

return {
    manifest = {
        id = "poe_economy",
        name = "Path of Exile Economy",
        version = "1.0.0",
        description = "Path of Exile 1 and 2 trade offers.",
        category = "games",
        default_enabled = false,
        commands = {
            trade_command("wts", "Post a sell offer"),
            trade_command("wtb", "Post a buy offer"),
        },

        config_schema = {
            type = "object",
            additionalProperties = false,
            properties = {
                trade_channel_id = { type = "string", pattern = "^([1-9][0-9]{0,19})?$" },
            },
        },
    },
    on_command = function(command, ctx)
        if command ~= "poe_wts" and command ~= "poe_wtb" then return {} end
        if not ctx.guild_id then
            return { reply("Trade offers require a server.", true) }
        end
        local options = ctx.options or {}
        local action = command:sub(5)

        local game = options.game
        local item = clean(options.item, 120)
        local price = clean(options.price, 60)
        if (game ~= "poe1" and game ~= "poe2") or not item or not price then
            return { reply("Enter a game, an item and a price.", true) }
        end
        local game_name = game == "poe1" and "PoE 1" or "PoE 2"
        local offer = ("**%s · %s**\n%s | %s"):format(game_name, action:upper(), item, price)
        local author = ctx.user_id
        if type(author) == "string" and #author <= 20 and author:match("^[1-9][0-9]*$") then
            offer = offer .. ("\n<@%s>"):format(author)
        end
        local channel = (ctx.config or {}).trade_channel_id
        if channel and channel ~= "" then
            return { { type = "send_message", channel_id = channel, content = offer } }
        end
        return { reply(offer, false) }
    end,
}
