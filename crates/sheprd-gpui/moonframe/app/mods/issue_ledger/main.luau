-- Issue Ledger (Concept 20 · Inspired by Linear & GitHub Issues)
-- Inverts the hierarchy: lists real Issue / PR origins first (ws.origin + ws.pr) and shows
-- the focused ticket's autonomous Spec -> Worktree -> Agent -> Diff -> PR progress.

local SHEPRD = "provider:sheprd"
local meta_row = use "sheprd-meta-row"
local agent_card = use "sheprd-agent-card"

local function is_random_slug(s: string?): boolean
	if type(s) ~= "string" or s == "" then return false end
	local cleaned = string.gsub(string.lower(s), "^worktree[/%-]", "")
	return string.match(cleaned, "^[a-z]+%-[a-z]+%-[0-9a-f][0-9a-f][0-9a-f][0-9a-f]$") ~= nil
end

local function index_agents(sheprd)
	local by_ws = {}
	local prio = { blocked = 1, working = 2, done = 3, idle = 4 }
	for _, a in sheprd.agents or {} do
		local k = `{a.endpoint or "local"}/{a.workspace or ""}`
		local entry = by_ws[k]
		if not entry then
			by_ws[k] = { count = 1, primary = a }
		else
			entry.count += 1
			local cur_p = prio[entry.primary.status or "idle"] or 5
			local new_p = prio[a.status or "idle"] or 5
			if new_p < cur_p or (new_p == cur_p and a.title and not entry.primary.title) then
				entry.primary = a
			end
		end
	end
	return by_ws
end

return mod {
	init = function(previous)
		return {
			active = previous and previous.active or false,
			project = previous and previous.project or "all",
		}
	end,
	update = function(state, msg)
		if type(msg) ~= "table" then return end
		if msg.active ~= nil then
			state.active = msg.active == true
		elseif msg.project then
			state.project = msg.project
		end
	end,
	view = function(state, app)
		if not state.active then return ui.column {} end
		local sheprd = app.sheprd or { workspaces = {}, agents = {} }
		local theme = app.sheprd_theme or {}

		local projects = { { id = "all", label = "All" } }
		local seen_proj = { all = true }
		for _, ws in sheprd.workspaces or {} do
			local pid = ws.project_id or ws.repo
			local pname = ws.project_name or ws.repo
			if pid and not seen_proj[pid] then
				seen_proj[pid] = true
				table.insert(projects, { id = pid, label = pname or pid })
			end
		end
		local active_proj = if state.project ~= "all" and seen_proj[state.project] then state.project else "all"

		local agents_by_ws = index_agents(sheprd)
		local issue_rows = {}
		local other_rows = {}
		for _, ws in sheprd.workspaces or {} do
			local pid = ws.project_id or ws.repo
			local pname = ws.project_name or ws.repo
			if active_proj == "all" or pid == active_proj then
				local ag = agents_by_ws[`{ws.endpoint or "local"}/{ws.id}`]
				local primary_agent = ag and ag.primary
				local st_raw = ws.agent_status
				local st_label = if st_raw and st_raw ~= "" and st_raw ~= "unknown" then st_raw else nil
				local st_col = (st_label and theme.status and theme.status[st_label]) or theme.muted
				local origin = ws.origin
				local has_ticket = origin ~= nil or ws.pr ~= nil
				local id_tag = if origin and origin.identifier then origin.identifier elseif ws.pr then ws.pr else nil
				local used_note = false
				local is_quiet = false
				local title
				if origin and origin.title and origin.title ~= "" then
					title = origin.title
				elseif primary_agent and primary_agent.title and primary_agent.title ~= "" and not is_random_slug(primary_agent.title) and primary_agent.title ~= ws.repo then
					title = primary_agent.title
				elseif ws.note and ws.note ~= "" then
					title = ws.note
					used_note = true
				elseif ws.label and ws.label ~= "" and not is_random_slug(ws.label) then
					title = ws.label
				else
					title = ws.label or "worktree"
					is_quiet = true
				end

				local card = agent_card {
					look = "tile",
					stack = "none",
					grow = false,
					selected = ws.focused == true,
					unread = (primary_agent and primary_agent.unread == true) or false,
					status = ws.agent_status,
					theme = theme,
					msg = { focus_workspace = ws.id, endpoint = ws.endpoint },
					to = SHEPRD,
					ui.row {
						align = "center",
						gap = "small",
						if id_tag then ui.text { id_tag, size = "small", weight = "bold", style = { color = ws.pr_color or theme.accent } } else false,
						ui.text { pname or "", size = "small", tone = "muted", weight = "semibold", truncate = true },
						ui.spacer(),
						if st_label then ui.text { st_label, size = "small", style = { color = st_col } } else false,
					},
					ui.text {
						title,
						size = "small",
						weight = if is_quiet then nil else "bold",
						tone = if is_quiet then "muted" else nil,
						truncate = true,
						style = { padding = { top = 3, bottom = 3 } },
					},
					meta_row {
						ws = ws,
						agent = primary_agent,
						multi = sheprd.multi == true,
						theme = theme,
						show_pr = origin ~= nil,
						skip_note = used_note,
					},
				}

				if has_ticket then table.insert(issue_rows, card) else table.insert(other_rows, card) end
			end
		end

		local proj_chips = {}
		if #projects > 2 then
			for _, proj in ipairs(projects) do
				local on = active_proj == proj.id
				table.insert(proj_chips, ui.row {
					shrink = false,
					cursor = "pointer",
					msg = { project = proj.id },
					style = {
						padding = { x = 7, y = 2 },
						radius = 999,
						border = "all",
						border_color = if on then theme.accent else theme.active,
						background = if on then theme.accent else theme.surface,
					},
					ui.text { proj.label, size = "small", weight = "semibold", style = { color = if on then theme.on_accent else theme.subtext } },
				})
			end
		end

		local all_rows = {}
		for _, row in ipairs(issue_rows) do table.insert(all_rows, row) end
		if #other_rows > 0 then
			table.insert(all_rows, ui.text { `UNLINKED WORKTREES ({#other_rows})`, size = "small", weight = "bold", tone = "muted", style = { padding = { top = 8 } } })
			for _, row in ipairs(other_rows) do table.insert(all_rows, row) end
		end

		return ui.column {
			grow = true,
			gap = "small",
			padding = "small",
			style = { background = theme.sidebar, border = "right", border_color = theme.active },
			ui.row {
				align = "center",
				shrink = false,
				ui.text { "ISSUE LEDGER", size = "small", weight = "bold", tone = "muted" },
				ui.spacer(),
				ui.badge { `{#issue_rows} linked` },
			},
			if #proj_chips > 0 then ui.row { scroll = "x", gap = "small", shrink = false, table.unpack(proj_chips) } else false,
			ui.column {
				grow = true,
				scroll = true,
				gap = "small",
				style = { padding = { bottom = 8 } },
				table.unpack(all_rows),
			},
		}
	end,
}
