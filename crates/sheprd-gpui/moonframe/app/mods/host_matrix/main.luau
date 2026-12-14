-- Host Matrix (Full-Canvas Per-Machine Columns — always unmerged by host)
-- One vertical column per machine showing live online status, CPU/MEM load,
-- and that host's workspaces & agents. Click any card to inspect in split pane.

local SHEPRD = "provider:sheprd"
local meta_row = use "sheprd-meta-row"
local agent_card = use "sheprd-agent-card"

local PRIORITY = { blocked = 0, working = 1, done = 2, idle = 3, unknown = 4 }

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
	if ws.origin and ws.origin.title and ws.origin.title ~= "" then
		return ws.origin.title, false, false
	end
	if primary_agent and primary_agent.title and primary_agent.title ~= "" and not is_random_slug(primary_agent.title) and primary_agent.title ~= ws.repo then
		return primary_agent.title, false, false
	end
	if ws.note and ws.note ~= "" then
		return ws.note, true, false
	end
	if ws.label and ws.label ~= "" and not is_random_slug(ws.label) then
		return ws.label, false, false
	end
	if ws.branch and ws.branch ~= "" and not is_random_slug(ws.branch) then
		return ws.branch, false, false
	end
	return ws.label or "worktree", false, true
end

local function collect_hosts(sheprd)
	local by_id = {}
	local order = {}
	local seen_ws = {}

	local function ensure_host(id: string, label: string, dev: any)
		if not by_id[id] then
			by_id[id] = {
				id = id,
				label = label,
				connected = if dev ~= nil then (dev.connected ~= false) else true,
				load = dev and dev.load or nil,
				items = {},
				backend_set = {},
				backend_list = {},
			}
			table.insert(order, id)
		elseif dev then
			by_id[id].connected = dev.connected ~= false
			by_id[id].load = dev.load or by_id[id].load
		end
		return by_id[id]
	end

	local function add_ws(host_entry, ws)
		local key = `{host_entry.id}/{ws.id}`
		if seen_ws[key] then return end
		seen_ws[key] = true
		table.insert(host_entry.items, ws)
		local b = ws.backend_label
		if type(b) == "string" and b ~= "" and not host_entry.backend_set[b] then
			host_entry.backend_set[b] = true
			table.insert(host_entry.backend_list, b)
		end
	end

	for _, dev in sheprd.devices or {} do
		local id = dev.id or "local"
		ensure_host(id, dev.label or id, dev)
	end
	for _, ws in sheprd.workspaces or {} do
		local id = ws.endpoint or "local"
		add_ws(ensure_host(id, ws.host or id, nil), ws)
	end
	for _, dev in sheprd.devices or {} do
		local id = dev.id or "local"
		local h = ensure_host(id, dev.label or id, dev)
		for _, ws in dev.workspaces or {} do
			add_ws(h, ws)
		end
	end
	return by_id, order
end

return mod {
	init = function(previous)
		return {
			active = previous and previous.active or false,
			filter = previous and previous.filter or "all", -- "all" | "active" | "working" | "blocked"
		}
	end,

	update = function(state, msg)
		if type(msg) ~= "table" then return end
		if msg.active ~= nil then
			state.active = msg.active == true
		elseif msg.filter then
			state.filter = msg.filter
		elseif msg.open_workspace then
			return state, {
				{ to = SHEPRD, msg = { focus_workspace = msg.open_workspace.id, endpoint = msg.open_workspace.endpoint } },
				{ to = "shell", msg = { show_overview_body = true } },
			}
		end
	end,

	view = function(state, app)
		if not state.active then return ui.column {} end
		local sheprd = app.sheprd or { workspaces = {}, devices = {}, agents = {} }
		local theme = app.sheprd_theme or {}
		local by_host, order = collect_hosts(sheprd)
		local agents_by_ws = index_agents(sheprd)

		local total_wt = 0
		local columns = {}
		local fixed_col_width = #order > 4

		for _, id in ipairs(order) do
			local h = by_host[id]
			local filtered = {}
			for _, ws in ipairs(h.items) do
				local ag = agents_by_ws[`{ws.endpoint or h.id}/{ws.id}`]
				local primary_agent = ag and ag.primary
				local st = (primary_agent and primary_agent.status) or ws.agent_status or "idle"
				local is_blocked = st == "blocked"
				local is_working = st == "working"
				local is_active = is_blocked or is_working or st == "done" or (primary_agent and primary_agent.unread)
				local keep = state.filter == "all"
					or (state.filter == "active" and is_active)
					or (state.filter == "working" and is_working)
					or (state.filter == "blocked" and is_blocked)
				if keep then
					local title, used_note, is_quiet = smart_ws_title(ws, primary_agent)
					table.insert(filtered, {
						ws = ws,
						ag = ag,
						primary = primary_agent,
						st = st,
						title = title,
						used_note = used_note,
						is_quiet = is_quiet,
					})
				end
			end
			table.sort(filtered, function(a, b)
				local pa = PRIORITY[a.st] or 4
				local pb = PRIORITY[b.st] or 4
				if pa ~= pb then return pa < pb end
				return a.title < b.title
			end)
			total_wt += #filtered

			local cards = {}
			for _, item in ipairs(filtered) do
				local ws = item.ws
				local a = item.primary
				local proj_label = ws.project_name or ws.repo
				table.insert(cards, agent_card {
					look = "tile",
					stack = "none",
					grow = false,
					selected = ws.focused == true,
					unread = (a and a.unread == true) or false,
					status = item.st,
					theme = theme,
					msg = { open_workspace = { id = ws.id, endpoint = ws.endpoint or h.id } },
					ui.row {
						align = "center",
						gap = "small",
						if proj_label and proj_label ~= "" then ui.text { proj_label, size = "small", weight = "semibold", tone = "muted", truncate = true } else false,
						ui.spacer(),
						if item.ag and item.ag.count > 1 then ui.text { `{item.ag.count}×`, size = "small", tone = "muted" } else false,
						if ws.pr then ui.text { ws.pr, size = "small", weight = "semibold", style = { color = ws.pr_color or theme.success } } else false,
					},
					ui.text {
						item.title,
						size = "small",
						weight = if item.is_quiet then "medium" else "bold",
						tone = if item.is_quiet then "muted" else nil,
						truncate = true,
						style = { padding = { top = 2, bottom = 3 } },
					},
					meta_row {
						ws = ws,
						agent = a,
						multi = false,
						show_host = false,
						theme = theme,
						show_pr = false,
						skip_note = item.used_note,
					},
				})
			end
			if #cards == 0 then
				table.insert(cards, ui.text { "No matching workspaces", size = "small", tone = "muted" })
			end

			local load = h.load
			local cpu_txt = if load and type(load.cpu) == "number" then `CPU {math.floor(load.cpu + 0.5)}%` else nil
			local mem_txt = if load and type(load.memory) == "number" then `MEM {math.floor(load.memory + 0.5)}%` else nil
			local backends_tag = if #h.backend_list > 1 then table.concat(h.backend_list, " · ") else nil

			table.insert(columns, ui.column {
				grow = not fixed_col_width,
				width = if fixed_col_width then 320 else nil,
				shrink = not fixed_col_width,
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
					ui.row {
						width = 8,
						height = 8,
						shrink = false,
						style = {
							radius = 4,
							background = if h.connected then (theme.success or "#22c55e") else theme.muted,
						},
					},
					ui.text { h.label, weight = "bold", truncate = true },
					ui.spacer(),
					ui.badge { tostring(#filtered) },
				},
				if cpu_txt or mem_txt or backends_tag then ui.row {
					align = "center",
					gap = "small",
					shrink = false,
					if cpu_txt then ui.text { cpu_txt, size = "small", tone = "muted", style = { color = load.cpu_color } } else false,
					if mem_txt then ui.text { mem_txt, size = "small", tone = "muted", style = { color = load.memory_color } } else false,
					ui.spacer(),
					if backends_tag then ui.text { backends_tag, size = "small", tone = "muted" } else false,
				} else false,
				ui.column { grow = true, scroll = true, gap = "small", table.unpack(cards) },
			})
		end

		local function pill(id: string, label: string)
			local on = state.filter == id
			return ui.row {
				shrink = false,
				cursor = "pointer",
				msg = { filter = id },
				style = {
					padding = { x = 9, y = 4 },
					radius = 7,
					border = "all",
					border_color = if on then theme.accent else theme.active,
					background = if on then theme.accent else theme.surface,
				},
				ui.text { label, size = "small", weight = "semibold", style = { color = if on then theme.on_accent else theme.foreground } },
			}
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
				ui.text { "HOST MATRIX · PER-MACHINE", size = "small", weight = "bold" },
				ui.badge { if #order == 1 then "1 host" else `{#order} hosts` },
				ui.badge { if total_wt == 1 then "1 workspace" else `{total_wt} workspaces` },
				ui.spacer(),
				pill("all", "All"),
				pill("active", "Active"),
				pill("working", "Working"),
				pill("blocked", "Blocked"),
			},
			ui.row {
				grow = true,
				scroll = if fixed_col_width then "x" else nil,
				gap = "normal",
				table.unpack(columns),
			},
		}
	end,
}
