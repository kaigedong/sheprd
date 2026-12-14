-- Swarm Radar (Concept 10 · Full-Canvas Concentric Urgency Command Center)
-- 2x2 urgency quadrants across the full window:
--   Bullseye (Needs You) | Ring 1 (Working Live)
--   Ring 2 (Done / Review) | Outer Rim (Idle)

local SHEPRD = "provider:sheprd"
local meta_row = use "sheprd-meta-row"
local agent_card = use "sheprd-agent-card"

local function is_random_slug(s: string?): boolean
	if type(s) ~= "string" or s == "" then return false end
	local cleaned = string.gsub(string.lower(s), "^worktree[/%-]", "")
	return string.match(cleaned, "^[a-z]+%-[a-z]+%-[0-9a-f][0-9a-f][0-9a-f][0-9a-f]$") ~= nil
end

local function harness_name(a)
	local raw = a.name or a.kind or "agent"
	if (raw == "herdr-acp" or raw == "sheprd-acp" or raw == "acp") and a.pane_name and a.pane_name ~= "" then
		local base = string.match(a.pane_name, "^([a-zA-Z]+)") or a.pane_name
		return string.upper(string.sub(base, 1, 1)) .. string.sub(base, 2)
	end
	return raw
end

local function smart_agent_title(a, ws): string
	if a.title and a.title ~= "" and not is_random_slug(a.title) and (not ws or a.title ~= ws.repo) then
		return a.title
	end
	if ws and ws.origin and ws.origin.title and ws.origin.title ~= "" then return ws.origin.title end
	if ws and ws.note and ws.note ~= "" then return ws.note end
	if ws and ws.label and ws.label ~= "" and not is_random_slug(ws.label) and ws.label ~= ws.repo then return ws.label end
	if ws and ws.branch and ws.branch ~= "" and not is_random_slug(ws.branch) and ws.branch ~= "main" and ws.branch ~= "master" then
		return ws.branch
	end
	local h = harness_name(a)
	local repo = (ws and ws.repo) or nil
	return if repo then `{h} · {repo}` else h
end

local function ring_section(title, tint, items, theme, urgent, multi)
	local chips = {}
	for _, item in ipairs(items) do
		local a = item.agent
		local ws = item.ws
		table.insert(chips, agent_card {
			look = "tile",
			stack = "none",
			grow = false,
			selected = a.focused == true,
			unread = a.unread == true,
			status = a.status,
			theme = theme,
			msg = { open_agent = { pane = a.pane, endpoint = a.endpoint } },
			ui.row {
				align = "center",
				gap = "small",
				ui.text { item.proj, size = "small", weight = "bold", tone = "muted" },
				ui.row { grow = true, ui.text { item.title, size = "small", weight = "semibold", truncate = true } },
				if ws and ws.pr then ui.text { ws.pr, size = "small", weight = "semibold", style = { color = ws.pr_color or theme.success } } else false,
				if a.drafted then ui.text { "Draft", size = "small", weight = "semibold", style = { color = theme.accent } } else false,
				ui.badge { harness_name(a) },
			},
			if ws and (ws.added ~= nil or ws.dirty or (ws.ahead and ws.ahead > 0) or (ws.branch and not is_random_slug(ws.branch) and ws.branch ~= "main" and ws.branch ~= "master")) then ui.row {
				style = { padding = { top = 3, left = 13 } },
				meta_row {
					ws = ws,
					agent = a,
					multi = multi,
					theme = theme,
					show_pr = false,
					show_harness = false,
				},
			} else false,
		})
	end
	if #chips == 0 then
		table.insert(chips, ui.text { "All clear", size = "small", tone = "muted" })
	end
	return ui.column {
		grow = true,
		gap = "small",
		style = {
			padding = { x = 12, y = 10 },
			radius = 14,
			border = "all",
			border_color = if urgent and #items > 0 then tint else theme.active,
			background = theme.sidebar,
		},
		ui.row {
			align = "center",
			gap = "small",
			shrink = false,
			ui.row { width = 9, height = 9, shrink = false, style = { radius = 5, background = tint } },
			ui.text { title, size = "small", weight = "bold", style = { color = tint }, truncate = true },
			ui.spacer(),
			ui.badge { tostring(#items) },
		},
		ui.column { grow = true, scroll = true, gap = "small", table.unpack(chips) },
	}
end

return mod {
	init = function(previous)
		return { active = previous and previous.active or false }
	end,

	update = function(state, msg)
		if type(msg) ~= "table" then return end
		if msg.active ~= nil then
			state.active = msg.active == true
		elseif msg.open_agent then
			return state, {
				{ to = SHEPRD, msg = { focus_pane = msg.open_agent.pane, endpoint = msg.open_agent.endpoint } },
				{ to = "shell", msg = { show_overview_body = true } },
			}
		end
	end,

	view = function(state, app)
		if not state.active then return ui.column {} end
		local sheprd = app.sheprd or { agents = {}, workspaces = {} }
		local theme = app.sheprd_theme or {}
		local ws_by = {}
		for _, dev in sheprd.devices or {} do
			for _, ws in dev.workspaces or {} do
				ws_by[`{ws.endpoint or dev.id or "local"}/{ws.id}`] = ws
			end
		end
		for _, ws in sheprd.workspaces or {} do
			ws_by[`{ws.endpoint or "local"}/{ws.id}`] = ws
		end

		local bullseye, working, done, idle = {}, {}, {}, {}
		for _, a in sheprd.agents or {} do
			local ws = ws_by[`{a.endpoint or "local"}/{a.workspace or ""}`]
			local item = { agent = a, ws = ws, proj = (ws and ws.project_name) or a.project_name or (ws and ws.repo) or "WS", title = smart_agent_title(a, ws) }
			if a.status == "blocked" then table.insert(bullseye, item)
			elseif a.status == "working" then table.insert(working, item)
			elseif a.status == "done" or a.unread then table.insert(done, item)
			else table.insert(idle, item)
			end
		end

		local sc = theme.status or {}
		local multi = sheprd.multi == true
		return ui.column {
			grow = true,
			gap = "normal",
			padding = "normal",
			style = { background = theme.background },
			ui.row {
				align = "center",
				gap = "small",
				shrink = false,
				ui.text { "SWARM RADAR · URGENCY GRAVITY", weight = "bold" },
				ui.spacer(),
				ui.badge { `{#(sheprd.agents or {})} agents` },
			},
			ui.row {
				grow = true,
				gap = "normal",
				ring_section("BULLSEYE · NEEDS YOU", sc.blocked or theme.danger or "#dc3545", bullseye, theme, true, multi),
				ring_section("RING 1 · WORKING LIVE", sc.working or theme.warning or "#c98a00", working, theme, false, multi),
			},
			ui.row {
				grow = true,
				gap = "normal",
				ring_section("RING 2 · DONE / REVIEW", sc.done or theme.success or "#0d9488", done, theme, false, multi),
				ring_section("OUTER RIM · IDLE", theme.muted or "#8c889b", idle, theme, false, multi),
			},
		}
	end,
}
