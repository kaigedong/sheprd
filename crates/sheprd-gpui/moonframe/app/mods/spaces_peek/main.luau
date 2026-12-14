-- Spaces & Peek (Concept 19 · Inspired by Arc Browser)
-- Top: 4 Pinned Essential super-tiles (Needs You, Working, Ready PRs, Hosts)
-- Middle: Space-scoped Pinned Worktrees + Today scratch list
-- Bottom: Space switcher tabs

local SHEPRD = "provider:sheprd"
local meta_row = use "sheprd-meta-row"

-- The lift of the selected row, as the Agents panel lifts its selected card.
local LIFT_SHADOW = "0 1px 2px #0000000f, 0 3px 10px #00000014"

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

local function smart_ws_title(ws, primary_agent): (string, boolean, boolean)
	if ws.origin and ws.origin.title and ws.origin.title ~= "" then return ws.origin.title, false, false end
	if primary_agent and primary_agent.title and primary_agent.title ~= "" and not is_random_slug(primary_agent.title) and primary_agent.title ~= ws.repo then
		return primary_agent.title, false, false
	end
	if ws.note and ws.note ~= "" then return ws.note, true, false end
	if ws.label and ws.label ~= "" and not is_random_slug(ws.label) then return ws.label, false, false end
	if ws.branch and ws.branch ~= "" and not is_random_slug(ws.branch) then return ws.branch, false, false end
	return ws.label or "worktree", false, true
end

return mod {
	init = function(previous)
		return {
			active = previous and previous.active or false,
			space = previous and previous.space or "all",
			filter_tile = nil, -- "blocked" | "working" | "prs" | nil
			host_filter = previous and previous.host_filter or "all",
		}
	end,

	update = function(state, msg)
		if type(msg) ~= "table" then return end
		if msg.active ~= nil then
			state.active = msg.active == true
		elseif msg.space then
			state.space = msg.space
			state.filter_tile = nil
		elseif msg.tile then
			state.filter_tile = if state.filter_tile == msg.tile then nil else msg.tile
		elseif msg.cycle_host then
			state.host_filter = msg.cycle_host
		end
	end,

	view = function(state, app)
		if not state.active then return ui.column {} end
		local sheprd = app.sheprd or { agents = {}, workspaces = {}, devices = {} }
		local theme = app.sheprd_theme or {}

		local blocked_n, working_n, pr_n = 0, 0, 0
		for _, a in sheprd.agents or {} do
			if a.status == "blocked" then blocked_n += 1
			elseif a.status == "working" then working_n += 1
			end
		end
		local spaces = { { id = "all", label = "All" } }
		local seen = { all = true }
		local host_list = {}
		local host_seen = {}
		for _, ws in sheprd.workspaces or {} do
			if ws.pr then pr_n += 1 end
			local pid = ws.project_id or ws.repo
			local pname = ws.project_name or ws.repo
			if pid and not seen[pid] then
				seen[pid] = true
				table.insert(spaces, { id = pid, label = pname or pid })
			end
			local h = ws.host or ws.endpoint
			if h and not host_seen[h] then
				host_seen[h] = true
				table.insert(host_list, h)
			end
		end
		local active_host = if state.host_filter ~= "all" and host_seen[state.host_filter] then state.host_filter else "all"
		local next_host = "all"
		if #host_list > 1 then
			if active_host == "all" then
				next_host = host_list[1]
			else
				for i, h in ipairs(host_list) do
					if h == active_host then
						next_host = host_list[i + 1] or "all"
						break
					end
				end
			end
		end

		local function essential_tile(id, label, count, tint)
			local on = state.filter_tile == id
			return ui.column {
				grow = true,
				gap = "none",
				cursor = "pointer",
				msg = { tile = id },
				style = {
					padding = { x = 9, y = 7 },
					radius = 11,
					border = "all",
					border_color = if on then theme.accent else theme.active,
					background = if on then theme.active else theme.surface,
				},
				ui.text { label, size = "small", weight = "bold", style = { color = tint or theme.subtext } },
				ui.text { tostring(count), size = "large", weight = "bold", style = { color = tint or theme.foreground } },
			}
		end

		local agents_by_ws = index_agents(sheprd)
		local pinned_rows = {}
		local today_rows = {}
		for _, ws in sheprd.workspaces or {} do
			local pid = ws.project_id or ws.repo
			local pname = ws.project_name or ws.repo
			local ws_host = ws.host or ws.endpoint
			local ok_space = state.space == "all" or pid == state.space
			local ok_host = active_host == "all" or ws_host == active_host
			local ok_tile = state.filter_tile == nil
				or (state.filter_tile == "blocked" and ws.agent_status == "blocked")
				or (state.filter_tile == "working" and ws.agent_status == "working")
				or (state.filter_tile == "prs" and ws.pr ~= nil)
			if ok_space and ok_host and ok_tile then
				local ag = agents_by_ws[`{ws.endpoint or "local"}/{ws.id}`]
				local primary_agent = ag and ag.primary
				local title, used_note, is_quiet = smart_ws_title(ws, primary_agent)
				local st_col = (theme.status and theme.status[ws.agent_status]) or theme.muted
				local is_pinned = ws.agent_status == "blocked" or ws.agent_status == "working" or ws.pr ~= nil or (primary_agent and primary_agent.unread)
				local row = ui.column {
					gap = "none",
					shrink = false,
					cursor = "pointer",
					msg = { focus_workspace = ws.id, endpoint = ws.endpoint },
					to = SHEPRD,
					style = {
						padding = { x = 9, y = if is_pinned then 7 else 5 },
						radius = 9,
						background = if ws.focused then theme.background else nil,
						shadow = if ws.focused then LIFT_SHADOW else nil,
					},
					ui.row {
						align = "center",
						gap = "small",
						ui.row { width = 7, height = 7, shrink = false, style = { radius = 4, background = st_col } },
						ui.row {
							grow = true,
							ui.text {
								title,
								size = "small",
								weight = if is_quiet then nil elseif ws.focused or is_pinned then "bold" else "semibold",
								tone = if is_quiet then "muted" else nil,
								truncate = true,
							},
						},
						if pname and state.space == "all" and pname ~= title then ui.text { pname, size = "small", tone = "muted", style = { opacity = 0.7 } } else false,
						if ws.pr then ui.text { ws.pr, size = "small", weight = "semibold", style = { color = ws.pr_color or theme.success } } else false,
					},
					if is_pinned or (ws.added ~= nil or ws.dirty or primary_agent ~= nil) then ui.row {
						style = { padding = { top = 2, left = 13 } },
						meta_row {
							ws = ws,
							agent = primary_agent,
							multi = sheprd.multi == true,
							theme = theme,
							show_pr = false,
							skip_note = used_note,
						},
					} else false,
				}
				if is_pinned then
					table.insert(pinned_rows, row)
				else
					table.insert(today_rows, row)
				end
			end
		end

		local space_btns = {}
		for _, sp in ipairs(spaces) do
			local on = state.space == sp.id
			table.insert(space_btns, ui.row {
				shrink = false,
				cursor = "pointer",
				msg = { space = sp.id },
				style = { padding = { x = 8, y = 3 }, radius = 999, background = if on then theme.accent else nil },
				ui.text { sp.label, size = "small", weight = "bold", style = { color = if on then theme.on_accent else theme.subtext } },
			})
		end

		local list_rows = {}
		if #pinned_rows > 0 then
			table.insert(list_rows, ui.text { `PINNED WORKTREES · {#pinned_rows}`, size = "small", weight = "bold", tone = "muted" })
			for _, r in ipairs(pinned_rows) do table.insert(list_rows, r) end
		end
		table.insert(list_rows, ui.row {
			shrink = false,
			style = { padding = { top = if #pinned_rows > 0 then 8 else 2 }, border = if #pinned_rows > 0 then "top" else nil, border_color = theme.active },
			ui.text { `TODAY · {#today_rows}`, size = "small", weight = "bold", tone = "muted" },
		})
		for _, r in ipairs(today_rows) do table.insert(list_rows, r) end

		return ui.column {
			grow = true,
			gap = "small",
			padding = "small",
			style = { background = theme.sidebar, border = "right", border_color = theme.active },
			-- 4 Pinned Essentials (2x2 grid)
			ui.row { gap = "small", shrink = false,
				essential_tile("blocked", "NEEDS YOU", blocked_n, theme.danger),
				essential_tile("prs", "OPEN PRs", pr_n, theme.success),
			},
			ui.row { gap = "small", shrink = false,
				essential_tile("working", "WORKING", working_n, theme.warning),
				ui.column {
					grow = true, gap = "none", cursor = "pointer",
					msg = if #host_list > 1 then { cycle_host = next_host } else { devices_overview = true },
					to = if #host_list > 1 then nil else SHEPRD,
					style = {
						padding = { x = 9, y = 7 },
						radius = 11,
						border = "all",
						border_color = if active_host ~= "all" then theme.accent else theme.active,
						background = if active_host ~= "all" then theme.active else theme.surface,
					},
					ui.text { if active_host ~= "all" then `HOST · {active_host}` else "HOSTS", size = "small", weight = "bold", tone = "muted", truncate = true },
					ui.text { tostring(math.max(#host_list, #(sheprd.devices or {}))), size = "large", weight = "bold" },
				},
			},
			-- Pinned + Today list
			ui.column {
				grow = true,
				scroll = true,
				gap = "small",
				style = { padding = { bottom = 8 } },
				table.unpack(list_rows),
			},
			-- Bottom Space Switcher
			ui.row {
				align = "center",
				scroll = "x",
				gap = "small",
				shrink = false,
				style = { padding = { top = 6 }, border = "top", border_color = theme.active },
				table.unpack(space_btns),
			},
		}
	end,
}
