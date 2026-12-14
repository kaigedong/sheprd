-- Agent Arena (Concept 16 · Full-Canvas Best-of-N Parallel Comparison)
-- Full-window 4-column contender comparison arena; clicking a lane opens the Agent Pane.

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

		local cards = {}
		local count = 0
		for _, a in sheprd.agents or {} do
			if count < 12 then
				count += 1
				local ws = ws_by[`{a.endpoint or "local"}/{a.workspace or ""}`]
				local title, used_note = smart_agent_title(a, ws)
				local st_col = (theme.status and theme.status[a.status]) or theme.muted
				table.insert(cards, agent_card {
					look = "tile",
					stack = "small",
					selected = a.focused == true,
					unread = a.unread == true,
					status = a.status,
					theme = theme,
					msg = { open_agent = { pane = a.pane, endpoint = a.endpoint } },
					ui.row {
						align = "center",
						gap = "small",
						ui.badge { `Lane {count}` },
						ui.text { harness_name(a), weight = "bold", truncate = true },
						ui.spacer(),
						ui.text { a.state or a.status or "idle", size = "small", weight = "bold", style = { color = st_col } },
					},
					ui.text { title, weight = "semibold", truncate = true },
					ui.text { (ws and ws.project_name) or a.project_name or (ws and ws.repo) or "Workspace", size = "small", tone = "muted", truncate = true },
					meta_row {
						ws = ws,
						agent = a,
						multi = sheprd.multi == true,
						theme = theme,
						show_harness = false,
						skip_note = used_note,
					},
				})
			end
		end

		local rows = {}
		local i = 1
		while i <= #cards do
			local cols = {}
			for c = 0, 3 do
				table.insert(cols, cards[i + c] or ui.row { grow = true })
			end
			table.insert(rows, ui.row { gap = "normal", shrink = false, table.unpack(cols) })
			i += 4
		end

		return ui.column {
			grow = true,
			gap = "normal",
			padding = "normal",
			style = { background = theme.background },
			ui.row {
				align = "center",
				gap = "small",
				shrink = false,
				ui.text { "AGENT ARENA · SIDE-BY-SIDE COMPARE", weight = "bold" },
				ui.badge { `{count} contenders` },
				ui.spacer(),
				ui.row {
					shrink = false,
					cursor = "pointer",
					msg = { command = "new_worktree" },
					to = SHEPRD,
					style = { padding = { x = 10, y = 5 }, radius = 8, background = theme.accent },
					ui.text { "+ Add Contender", size = "small", weight = "semibold", style = { color = theme.on_accent } },
				},
			},
			ui.column { grow = true, scroll = true, gap = "normal", table.unpack(rows) },
		}
	end,
}
