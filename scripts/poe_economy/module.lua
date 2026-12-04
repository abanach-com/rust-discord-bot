local function game_option()
    return {
        type = "string", name = "game", description = "Game (defaults to the configured game)",
        choices = {
            { name = "Path of Exile 1", value = "poe1" },
            { name = "Path of Exile 2", value = "poe2" },
        },
    }
end

local function command(leaf, description, aliases, options)
    return {
        name = "poe_" .. leaf,
        description = description,
        slash_group = "poe",
        slash_subcommand = leaf,
        prefix_aliases = aliases,
        options = options or {},
    }
end

local function trade(leaf, description)
    return command(leaf, description, { leaf }, {
        { type = "string", name = "item", description = "Item or currency",
            required = true, min_length = 1, max_length = 120 },
        { type = "string", name = "price", description = "Asking or offered price",
            required = true, min_length = 1, max_length = 60 },
        game_option(),
    })
end

local function market(leaf, description)
    local options = {}
    if leaf ~= "league" then
        options[1] = {
            type = "string", name = "item", description = "Currency name",
            required = leaf == "trend", min_length = 1, max_length = 120,
        }
    end
    options[#options + 1] = game_option()
    return command(leaf, description, { leaf }, options)
end

local function watchlist()
    return command("watchlist", "Manage your currency price alerts", { "watchlist" }, {
        { type = "string", name = "operation", description = "List, set or remove a price watch",
            choices = {
                { name = "List", value = "list" },
                { name = "Set", value = "set" },
                { name = "Remove", value = "remove" },
            } },
        game_option(),
        { type = "string", name = "item", description = "Currency name", min_length = 1, max_length = 120 },
        { type = "string", name = "direction", description = "When to alert (inclusive)",
            choices = {
                { name = "At or above", value = "above" },
                { name = "At or below", value = "below" },
            } },
        { type = "number", name = "threshold", description = "Positive threshold in Chaos Orbs" },
        { type = "string", name = "league", description = "Economy league (defaults to the configured league)",
            min_length = 1, max_length = 120 },
    })
end

local function watch_operation(options, league)
    local operation = options.operation or "list"
    if operation == "list" and not (options.item or options.direction or options.threshold or options.league) then
        return { op = "watch_list" }
    end
    if options.item and league and league ~= "" then
        if operation == "set" and options.direction and options.threshold and options.threshold > 0 then
            return { op = "watch_set", league = league, item = options.item,
                direction = options.direction, threshold = options.threshold }
        end
        if operation == "remove" and not (options.direction or options.threshold) then
            return { op = "watch_remove", league = league, item = options.item }
        end
    end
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
        description = "Path of Exile 1 and 2 economy, trade offers and PoB lists.",
        category = "games",
        default_enabled = false,
        commands = {
            trade("wts", "Post a sell offer"),
            trade("wtb", "Post a buy offer"),
            market("price", "Read a current currency price or the market snapshot"),
            market("trend", "Read the currency trend and its counter currency"),
            market("league", "Read the selected economy league"),
            watchlist(),
            command("pob", "List builds visible to you", { "pob" }, { game_option() }),
            command("help", "List available economy and trade commands", { "poehelp", "poeinfo" }),
        },
        config_schema = {
            type = "object",
            additionalProperties = false,
            properties = {
                trade_channel_id = { type = "string", pattern = "^([1-9][0-9]{0,19})?$" },
                default_game = { type = "string", enum = { "poe1", "poe2" } },
                watch_dms_enabled = { type = "boolean" },
                league_poe1 = { type = "string", maxLength = 120 },
                league_poe2 = { type = "string", maxLength = 120 },
            },
        },
    },
    on_command = function(name, ctx)
        if not ctx.guild_id then return { reply("PoE commands require a server.", true) } end

        local options, config = ctx.options or {}, ctx.config or {}
        local game = options.game or (config.default_game == "poe2" and "poe2" or "poe1")
        if game ~= "poe1" and game ~= "poe2" then
            return { reply("Choose PoE 1 or PoE 2.", true) }
        end
        local action = name:sub(5)
        if action == "help" then
            return { reply("Use /poe price, trend, league, watchlist, wts, wtb or pob.", true) }
        end
        if action == "watchlist" then
            local operation = watch_operation(options, options.league or config["league_" .. game])
            if not operation then
                return { reply("List your watches, set a currency with a league, direction and positive Chaos threshold, or remove a currency with its league.", true) }
            end
            return { { type = "poe", game = game, operation = operation } }
        end
        if action == "pob" then
            return { { type = "poe", game = game, operation = { op = "planner_list" } } }
        end
        if action == "price" or action == "trend" or action == "league" then
            local league = config["league_" .. game]
            if league == "" then league = nil end
            return { {
                type = "poe", game = game,
                operation = { op = action, item = options.item, league = league },
            } }
        end
        if action ~= "wts" and action ~= "wtb" then return {} end

        local item = clean(options.item, 120)
        local price = clean(options.price, 60)
        if not item or not price then
            return { reply("Enter an item and a price.", true) }
        end
        local game_name = game == "poe1" and "PoE 1" or "PoE 2"
        local offer = ("**%s · %s**\n%s | %s"):format(game_name, action:upper(), item, price)
        local author = ctx.user_id
        if type(author) == "string" and #author <= 20 and author:match("^[1-9][0-9]*$") then
            offer = offer .. ("\n<@%s>"):format(author)
        end
        return { { type = "send_message", channel_id = config.trade_channel_id ~= "" and config.trade_channel_id or nil, content = offer } }
    end,
}
