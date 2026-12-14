-- Factory Pipeline (Concept 03 · Full-Canvas Lifecycle Conveyor)
-- 4 full-height Kanban columns: Needs You -> Working -> Review / Done -> Parked.
-- Clicking any card focuses that agent and slides open the resizable Agent Pane.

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

local function smart_agent_title(a, ws): (string, boolean)
	if a.title and a.title ~= "" and not is_random_slug(a.title) and (not ws or a.title ~= ws.repo) then
		return a.title, false
	end
	if ws and ws.origin and ws.origin.title and ws.origin.title ~= "" then return ws.origin.title, false end
	if ws and ws.note and ws.note ~= "" then return ws.note, true end
	if ws and ws.label and ws.label ~= "" and not is_random_slug(ws.label) and ws.label ~= ws.repo then return ws.label, false end
	if ws and ws.branch and ws.branch ~= "" and not is_random_slug(ws.branch) and ws.branch ~= "main" and ws.branch ~= "master" then
		return ws.branch, false
	end
	local h = harness_name(a)
	local repo = (ws and ws.repo) or nil
	return if repo then `{h} · {repo}` else h, false
end

local function lane_column(title, tint, items, theme, multi)
	local cards = {}
	for _, item in ipairs(items) do
		local ws = item.ws
		local a = item.agent
		local msg = if a then { open_agent = { pane = a.pane, endpoint = a.endpoint } } else { open_workspace = { id = ws.id, endpoint = ws.endpoint } }
		table.insert(cards, agent_card {
			look = "tile",
			stack = "small",
			grow = false,
			selected = if a then a.focused == true else (ws and ws.focused == true) or false,
			unread = (a and a.unread == true) or false,
			status = (a and a.status) or (ws and ws.agent_status),
			theme = theme,
			msg = msg,
			ui.row {
				align = "center",
				gap = "small",
				if (ws and ws.project_name) or (a and a.project_name) or (ws and ws.repo) then ui.text { (ws and ws.project_name) or (a and a.project_name) or (ws and ws.repo), size = "small", weight = "semibold", tone = "muted", truncate = true } else false,
				ui.spacer(),
				if ws and ws.pr then ui.text { ws.pr, size = "small", weight = "semibold", style = { color = ws.pr_color or theme.success } } else false,
			},
			ui.text { item.title, size = "small", weight = "bold", truncate = true },
			meta_row {
				ws = ws,
				agent = a,
				multi = multi,
				theme = theme,
				show_pr = false,
				skip_note = item.used_note,
			},
		})
	end
	if #cards == 0 then
		table.insert(cards, ui.text { "Empty", size = "small", tone = "muted" })
	end
	return ui.column {
		grow = true,
		gap = "small",
		padding = "normal",
		style = {
			background = theme.sidebar,
			radius = 12,
			border = "all",
			border_color = theme.active,
		},
		ui.row {
			align = "center",
			gap = "small",
			shrink = false,
			ui.row { width = 8, height = 8, shrink = false, style = { radius = 4, background = tint } },
			ui.text { title, size = "small", weight = "bold", truncate = true },
			ui.spacer(),
			ui.badge { tostring(#items) },
		},
		ui.column { grow = true, scroll = true, gap = "small", table.unpack(cards) },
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
		elseif msg.open_workspace then
			return state, {
				{ to = SHEPRD, msg = { focus_workspace = msg.open_workspace.id, endpoint = msg.open_workspace.endpoint } },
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

		local blocked, working, review, parked = {}, {}, {}, {}
		for _, a in sheprd.agents or {} do
			local ws = ws_by[`{a.endpoint or "local"}/{a.workspace or ""}`]
			local title, used_note = smart_agent_title(a, ws)
			local entry = {
				agent = a,
				ws = ws,
				title = title,
				used_note = used_note,
			}
			if a.status == "blocked" then table.insert(blocked, entry)
			elseif a.status == "working" then table.insert(working, entry)
			elseif a.status == "done" or a.unread or (ws and ws.pr ~= nil) then table.insert(review, entry)
			else table.insert(parked, entry)
			end
		end

		local sc = theme.status or {}
		local multi = sheprd.multi == true
		return ui.row {
			grow = true,
			gap = "normal",
			padding = "normal",
			style = { background = theme.background },
			lane_column("1 · NEEDS YOU", sc.blocked or theme.danger or "#dc3545", blocked, theme, multi),
			lane_column("2 · WORKING", sc.working or theme.warning or "#c98a00", working, theme, multi),
			lane_column("3 · REVIEW & PR", sc.done or theme.success or "#0d9488", review, theme, multi),
			lane_column("4 · PARKED", theme.muted or "#8c889b", parked, theme, multi),
		}
	end,
}
