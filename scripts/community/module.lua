local t = (rustybot and rustybot.t) or (zuckerbot and zuckerbot.t) or function(k) return k end

local function reply(content)
    return {
        {
            type = "reply",
            content = zuckerbot.truncate(content, 2000),
            ephemeral = true,
        },
    }
end

local function safe(value, limit)
    return zuckerbot.truncate(zuckerbot.escape_mentions(value or ""), limit or 1500)
end

local function destination(ctx, key, label)
    local value = ctx.config[key]
    if not value or value == "" then
        return nil, reply(t("modules.community.no_channel", { label = label }, ctx))
    end
    return value, nil
end

local function accepted(message, channel_id, event, data)
    return {
        {
            type = "publish_submission",
            channel_id = channel_id,
            content = data.message,
            success_reply = message,
            audit_event = event,
            audit_data = data.audit or {},
        },
    }
end

-- Compact 5-by-7 lettering for the renderer's path-only SVG profile.
local card_glyphs = {
    A = {14, 17, 17, 31, 17, 17, 17}, B = {30, 17, 17, 30, 17, 17, 30},
    C = {14, 17, 16, 16, 16, 17, 14}, D = {30, 17, 17, 17, 17, 17, 30},
    E = {31, 16, 16, 30, 16, 16, 31}, F = {31, 16, 16, 30, 16, 16, 16},
    G = {14, 17, 16, 23, 17, 17, 15}, H = {17, 17, 17, 31, 17, 17, 17},
    I = {14, 4, 4, 4, 4, 4, 14}, J = {7, 2, 2, 2, 18, 18, 12},
    K = {17, 18, 20, 24, 20, 18, 17}, L = {16, 16, 16, 16, 16, 16, 31},
    M = {17, 27, 21, 21, 17, 17, 17}, N = {17, 25, 21, 19, 17, 17, 17},
    O = {14, 17, 17, 17, 17, 17, 14}, P = {30, 17, 17, 30, 16, 16, 16},
    Q = {14, 17, 17, 17, 21, 18, 13}, R = {30, 17, 17, 30, 20, 18, 17},
    S = {15, 16, 16, 14, 1, 1, 30}, T = {31, 4, 4, 4, 4, 4, 4},
    U = {17, 17, 17, 17, 17, 17, 14}, V = {17, 17, 17, 17, 17, 10, 4},
    W = {17, 17, 17, 21, 21, 21, 10}, X = {17, 17, 10, 4, 10, 17, 17},
    Y = {17, 17, 10, 4, 4, 4, 4}, Z = {31, 1, 2, 4, 8, 16, 31},
    ["0"] = {14, 17, 19, 21, 25, 17, 14}, ["1"] = {4, 12, 4, 4, 4, 4, 14},
    ["2"] = {14, 17, 1, 2, 4, 8, 31}, ["3"] = {30, 1, 1, 14, 1, 1, 30},
    ["4"] = {2, 6, 10, 18, 31, 2, 2}, ["5"] = {31, 16, 16, 30, 1, 1, 30},
    ["6"] = {14, 16, 16, 30, 17, 17, 14}, ["7"] = {31, 1, 2, 4, 8, 8, 8},
    ["8"] = {14, 17, 17, 14, 17, 17, 14}, ["9"] = {14, 17, 17, 15, 1, 1, 14},
    ["-"] = {0, 0, 0, 31, 0, 0, 0}, ["_"] = {0, 0, 0, 0, 0, 0, 31},
    ["."] = {0, 0, 0, 0, 0, 0, 4}, [" "] = {0, 0, 0, 0, 0, 0, 0},
    ["?"] = {14, 17, 1, 2, 4, 0, 4},
}

local card_polish_letters = {
    ["Ą"] = "A", ["ą"] = "A", ["Ć"] = "C", ["ć"] = "C", ["Ę"] = "E", ["ę"] = "E",
    ["Ł"] = "L", ["ł"] = "L", ["Ń"] = "N", ["ń"] = "N", ["Ó"] = "O", ["ó"] = "O",
    ["Ś"] = "S", ["ś"] = "S", ["Ź"] = "Z", ["ź"] = "Z", ["Ż"] = "Z", ["ż"] = "Z",
}

local function card_text_path(label, x, y, scale)
    local segments = {}
    local square = string.format("h%dv%dh%dz", scale, scale, -scale)
    for _, codepoint in utf8.codes(label) do
        local letter = utf8.char(codepoint)
        local rows = card_glyphs[card_polish_letters[letter] or letter:upper()] or card_glyphs["?"]
        for row, bits in ipairs(rows) do
            for column = 0, 4 do
                if bits & (1 << (4 - column)) ~= 0 then
                    segments[#segments + 1] = string.format("M%d %d%s", x + column * scale, y + (row - 1) * scale, square)
                end
            end
        end
        x = x + 6 * scale
    end
    return table.concat(segments)
end

local function blessing_card(ctx)
    local display_name = zuckerbot.truncate(ctx.user_name:match("^%s*(.-)%s*$"), 22)
    if display_name == "" then display_name = "Player" end
    -- Only generated numeric path coordinates enter the template.
    local svg = string.format([[
<svg xmlns="http://www.w3.org/2000/svg" width="640" height="224">
  <rect x="4" y="4" width="632" height="216" rx="24" fill="#201b35" stroke="#f4c679" stroke-width="2"/>
  <rect x="28" y="28" width="112" height="168" rx="18" fill="#372b52"/>
  <circle cx="84" cy="112" r="30" fill="#f4c679"/>
  <path d="M84 67v11M84 146v11M39 112h11M118 112h11M52 80l8 8M108 136l8 8M52 144l8 -8M108 88l8 -8" fill="none" stroke="#f4c679" stroke-width="4" stroke-linecap="round"/>
  <path d="M168 151H612" stroke="#655386" stroke-width="2"/>
  <path fill="#f4c679" d="%s"/>
  <path fill="#fff5da" d="%s"/>
  <path fill="#cdbfe0" d="%s"/>
</svg>]], card_text_path("DAILY BLESSING", 168, 50, 3),
        card_text_path(display_name, 168, 100, 3), card_text_path("PLAYER CARD", 168, 169, 2))
    return {{ type = "render_card", svg = svg }}
end

return {
    manifest = {
        id = "community",
        name = "Community Hub",
        version = "1.0.0",
        description = t("modules.community.description"),
        category = "community",
        default_enabled = false,
        commands = {
            {
                name = "card",
                slash_group = "blessing",
                description = "Render your Daily Blessing player card.",
                contexts = { "guild" },
                integration_types = { "guild" },
            },
            {
                name = "suggest",
                description = "Forward suggestion to configured community channel.",
                dm_permission = false,
                options = {
                    { type = "string", name = "text", description = "Suggestion content.", required = true, min_length = 5, max_length = 1500 },
                    {
                        type = "string",
                        name = "category",
                        description = "Kategoria sugestii.",
                        required = false,
                        choices = {
                            { name = "Serwer", value = "server" },
                            { name = "Discord", value = "discord" },
                            { name = "Event", value = "event" },
                            { name = "Inne", value = "other" },
                        },
                    },
                },
            },
            {
                name = "report",
                description = "Send private report to server staff team.",
                dm_permission = false,
                options = {
                    { type = "string", name = "reason", description = "Reason for report.", required = true, min_length = 5, max_length = 1200 },
                    { type = "user", name = "user", description = "Optionally reported user.", required = false },
                    { type = "string", name = "evidence", description = "Link, message ID, or extra context.", required = false, max_length = 500 },
                },
            },
            {
                name = "feedback",
                description = "Send rating and feedback to administrators.",
                dm_permission = false,
                options = {
                    { type = "integer", name = "rating", description = "Ocena od 1 do 5.", required = true, min_value = 1, max_value = 5 },
                    { type = "string", name = "message", description = "Feedback content.", required = true, min_length = 3, max_length = 1200 },
                },
            },
            {
                name = "apply",
                description = "Submit an application to selected department or team.",
                dm_permission = false,
                options = {
                    { type = "string", name = "topic", description = "Role, department, or application type.", required = true, min_length = 2, max_length = 80 },
                    { type = "string", name = "application", description = "Application content.", required = true, min_length = 20, max_length = 1500 },
                },
            },
            {
                name = "bugreport",
                description = "Report a bug with reproduction steps.",
                dm_permission = false,
                options = {
                    {
                        type = "string",
                        name = "severity",
                        description = "Bug severity impact.",
                        required = true,
                        choices = {
                            { name = "Niski", value = "low" },
                            { name = "Medium", value = "medium" },
                            { name = "Wysoki", value = "high" },
                            { name = "Krytyczny", value = "critical" },
                        },
                    },
                    { type = "string", name = "description", description = "What is not working?", required = true, min_length = 5, max_length = 900 },
                    { type = "string", name = "steps", description = "How to reproduce the problem?", required = false, max_length = 700 },
                },
            },
        },
        config_schema = {
            type = "object",
            additionalProperties = false,
            properties = {
                suggestion_channel_id = { type = { "string", "null" }, title = "Suggestions Channel" },
                report_channel_id = { type = { "string", "null" }, title = "Private Reports Channel" },
                feedback_channel_id = { type = { "string", "null" }, title = "Feedback Channel" },
                application_channel_id = { type = { "string", "null" }, title = "Applications Channel" },
                bug_channel_id = { type = { "string", "null" }, title = "Bug Reports Channel" },
            },
        },
    },

    on_command = function(command, ctx)
        if command == "card" then
            return blessing_card(ctx)
        end

        if command == "suggest" then
            local channel_id, error_reply = destination(ctx, "suggestion_channel_id", "sugestie")
            if not channel_id then return error_reply end
            local category = ctx.options.category or "other"
            local text = safe(ctx.options.text)
            return accepted(
                "Suggestion has been submitted. Thank you!",
                channel_id,
                "suggestion_created",
                {
                    message = string.format("💡 **Nowa sugestia**\nAuthor: <@%s> (`%s`)\nKategoria: `%s`\n\n%s", ctx.user_id, ctx.user_id, category, text),
                    audit = { author_id = ctx.user_id, category = category },
                }
            )
        end

        if command == "report" then
            local channel_id, error_reply = destination(ctx, "report_channel_id", "reports")
            if not channel_id then return error_reply end
            local target = ctx.options.user
            local target_line = target and ("<@" .. target .. "> (`" .. target .. "`)") or "Nie wskazano"
            local evidence = safe(ctx.options.evidence or "Nie podano", 500)
            local reason = safe(ctx.options.reason, 1200)
            return accepted(
                "Report has been safely delivered to staff.",
                channel_id,
                "user_report_created",
                {
                    message = string.format("🚨 **Private Report**\nReporter: <@%s> (`%s`)\nTarget: %s\nEvidence/context: %s\n\n**Reason:**\n%s", ctx.user_id, ctx.user_id, target_line, evidence, reason),
                    audit = { reporter_id = ctx.user_id, target_user_id = target, has_evidence = ctx.options.evidence ~= nil },
                }
            )
        end

        if command == "feedback" then
            local channel_id, error_reply = destination(ctx, "feedback_channel_id", "feedback")
            if not channel_id then return error_reply end
            local rating = math.tointeger(ctx.options.rating) or 1
            local stars = string.rep("⭐", rating)
            local message = safe(ctx.options.message, 1200)
            return accepted(
                "Feedback has been delivered. Thank you!",
                channel_id,
                "feedback_created",
                {
                    message = string.format("📝 **Nowy feedback**\nAuthor: <@%s> (`%s`)\nOcena: %s (`%d/5`)\n\n%s", ctx.user_id, ctx.user_id, stars, rating, message),
                    audit = { author_id = ctx.user_id, rating = rating },
                }
            )
        end

        if command == "apply" then
            local channel_id, error_reply = destination(ctx, "application_channel_id", "podania")
            if not channel_id then return error_reply end
            local topic = safe(ctx.options.topic, 80)
            local application = safe(ctx.options.application, 1500)
            return accepted(
                "Application has been submitted for review.",
                channel_id,
                "application_created",
                {
                    message = string.format("📨 **Nowe podanie**\nApplicant: <@%s> (`%s`)\nTemat: **%s**\n\n%s", ctx.user_id, ctx.user_id, topic, application),
                    audit = { applicant_id = ctx.user_id, topic = topic },
                }
            )
        end

        if command == "bugreport" then
            local channel_id, error_reply = destination(ctx, "bug_channel_id", "bug reports")
            if not channel_id then return error_reply end
            local severity = ctx.options.severity
            local description = safe(ctx.options.description, 900)
            local steps = safe(ctx.options.steps or "Nie podano", 700)
            return accepted(
                "Bug report has been submitted.",
                channel_id,
                "bug_report_created",
                {
                    message = string.format("🐞 **Bug Report**\nAuthor: <@%s> (`%s`)\nSeverity: `%s`\n\n**Description:**\n%s\n\n**Kroki odtworzenia:**\n%s", ctx.user_id, ctx.user_id, severity, description, steps),
                    audit = { author_id = ctx.user_id, severity = severity },
                }
            )
        end

        return {}
    end,
}
