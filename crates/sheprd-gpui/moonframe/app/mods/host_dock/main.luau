-- Host Dock (Per-machine mirror of Project Dock — always unmerged by host)
-- Column 1: Machines rail with online status, CPU/MEM load, and attention counts
-- Column 2: Clean flat Worktree & Agent Deck for ONLY the chosen host

local SHEPRD = "provider:sheprd"
local meta_row = use "sheprd-meta-row"
local agent_card = use "sheprd-agent-card"

-- The lift of the selected column entry, as the Agents panel lifts its selected card.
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
				selected = if dev ~= nil then (dev.selected == true) else false,
				load = dev and dev.load or nil,
				items = {},
				backend_set = {},
				backend_list = {},
				blocked = 0,
				working = 0,
				done = 0,
			}
			table.insert(order, id)
		elseif dev then
			by_id[id].connected = dev.connected ~= false
			by_id[id].selected = dev.selected == true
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
		if ws.agent_status == "blocked" then host_entry.blocked += 1
		elseif ws.agent_status == "working" then host_entry.working += 1
		elseif ws.agent_status == "done" then host_entry.done += 1
		end
	end

	-- Register all devices in their display order first.
	for _, dev in sheprd.devices or {} do
		local id = dev.id or "local"
		ensure_host(id, dev.label or id, dev)
	end
	-- Attach enriched workspaces (includes backend/project metadata across all visible hosts).
	for _, ws in sheprd.workspaces or {} do
		local id = ws.endpoint or "local"
		local h = ensure_host(id, ws.host or id, nil)
		add_ws(h, ws)
	end
	-- Fallback: attach any remaining workspaces listed directly under each device (e.g. merge_hosts = false).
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
			host = previous and previous.host or nil,
			mode = previous and previous.mode or "all", -- "all" | "active" | "worktrees"
			backend = previous and previous.backend or "all",
		}
	end,

	update = function(state, msg)
		if type(msg) ~= "table" then return end
		if msg.active ~= nil then state.active = msg.active == true
		elseif msg.host then
			state.host = msg.host
			state.backend = "all"
		elseif msg.mode then state.mode = msg.mode
		elseif msg.backend then state.backend = msg.backend
		end
	end,

	view = function(state, app)
		if not state.active then return ui.column {} end
		local sheprd = app.sheprd or { workspaces = {}, devices = {}, agents = {} }
		local theme = app.sheprd_theme or {}
		local by_host, order = collect_hosts(sheprd)

		local selected_host = nil
		for _, id in ipairs(order) do
			if by_host[id].selected then
				selected_host = id
				break
			end
		end
		local active_host = if state.host and by_host[state.host] then state.host else (selected_host or order[1])

		local function host_row_height(i)
			local h = by_host[order[i]]
			local load = h and h.load
			local has_load = load and (type(load.cpu) == "number" or type(load.memory) == "number")
			return if has_load then 82 else 64
		end

		local function render_host_row(i)
			local id = order[i]
			local h = by_host[id]
			local sel = id == active_host
			local load = h.load
			local cpu_txt = if load and type(load.cpu) == "number" then `CPU {math.floor(load.cpu + 0.5)}%` else nil
			local mem_txt = if load and type(load.memory) == "number" then `MEM {math.floor(load.memory + 0.5)}%` else nil
			local backends_tag = if #h.backend_list > 1 then table.concat(h.backend_list, "·") else nil
			return ui.column {
				key = `host_{i}`,
				grow = true,
				gap = "none",
				style = { padding = { bottom = 6 } },
				ui.column {
					grow = true,
					gap = "none",
					msg = { host = id },
					style = {
						padding = { x = 9, y = 8 },
						radius = 10,
						background = if sel then theme.background elseif theme.foreground then `{theme.foreground}0d` else theme.surface,
						shadow = if sel then LIFT_SHADOW else nil,
					},
					ui.row {
						align = "center",
						gap = "small",
						ui.row {
							width = 7,
							height = 7,
							shrink = false,
							style = {
								radius = 4,
								background = if h.connected then (theme.success or "#22c55e") else theme.muted,
							},
						},
						ui.text { h.label, weight = "bold", truncate = true },
					},
					if cpu_txt or mem_txt then ui.row {
						gap = "small",
						style = { padding = { top = 3 } },
						if cpu_txt then ui.text { cpu_txt, size = "small", tone = "muted", style = { color = load.cpu_color } } else false,
						if mem_txt then ui.text { mem_txt, size = "small", tone = "muted", style = { color = load.memory_color } } else false,
					} else false,
					ui.row {
						gap = "small",
						style = { padding = { top = 3 } },
						ui.text { `{#h.items} wt`, size = "small", tone = "muted" },
						if backends_tag then ui.text { backends_tag, size = "small", tone = "muted" } else false,
						if h.blocked > 0 then ui.text { `{h.blocked} blocked`, size = "small", weight = "bold", style = { color = theme.danger } } else false,
						if h.working > 0 then ui.text { `{h.working} live`, size = "small", weight = "semibold", style = { color = theme.warning } } else false,
						if h.done > 0 then ui.text { `{h.done} done`, size = "small", style = { color = theme.success } } else false,
					},
				},
			}
		end

		local agents_by_ws = index_agents(sheprd)
		local wt_items = {}
		local chosen = active_host and by_host[active_host]
		local active_backend = if chosen and state.backend ~= "all" and chosen.backend_set[state.backend] then state.backend else "all"
		if chosen then
			for _, ws in ipairs(chosen.items) do
				local ag = agents_by_ws[`{ws.endpoint or chosen.id}/{ws.id}`]
				local primary_agent = ag and ag.primary
				local is_active = ws.agent_status == "blocked" or ws.agent_status == "working" or ws.agent_status == "done" or (primary_agent and primary_agent.unread)
				local keep = (state.mode == "all"
					or (state.mode == "active" and is_active)
					or (state.mode == "worktrees" and ws.linked == true))
					and (active_backend == "all" or ws.backend_label == active_backend)
				if keep then
					table.insert(wt_items, { ws = ws, ag = ag, primary_agent = primary_agent })
				end
			end
		end

		local function render_wt_row(i)
			local entry = wt_items[i]
			local ws = entry.ws
			local ag = entry.ag
			local primary_agent = entry.primary_agent
			local title, used_note, is_quiet = smart_ws_title(ws, primary_agent)
			local proj_label = ws.project_name or ws.repo
			return ui.column {
				key = `hwt_{i}`,
				grow = true,
				gap = "none",
				style = { padding = { bottom = 6 } },
				agent_card {
					look = "tile",
					stack = "none",
					selected = ws.focused == true,
					unread = (primary_agent and primary_agent.unread == true) or false,
					status = ws.agent_status,
					theme = theme,
					msg = { focus_workspace = ws.id, endpoint = ws.endpoint or chosen.id },
					to = SHEPRD,
					context = { menu = "workspace", workspace = ws.id, endpoint = ws.endpoint or chosen.id },
					ui.row {
						align = "center",
						gap = "small",
						if proj_label and proj_label ~= "" and proj_label ~= title then
							ui.text { proj_label, size = "small", weight = "semibold", tone = "muted", truncate = true }
						else false,
						ui.spacer(),
						if ag and ag.count > 1 then ui.text { `{ag.count}×`, size = "small", tone = "muted" } else false,
						if ws.pr then ui.text { ws.pr, size = "small", weight = "semibold", style = { color = ws.pr_color or theme.success } } else false,
					},
					ui.text {
						title,
						size = if is_quiet then "small" else nil,
						weight = if is_quiet then "medium" else "bold",
						tone = if is_quiet then "muted" else nil,
						truncate = true,
						style = { padding = { top = 2 } },
					},
					ui.row {
						style = { padding = { top = 3 } },
						meta_row {
							ws = ws,
							agent = primary_agent,
							multi = false,
							show_host = false,
							theme = theme,
							show_pr = false,
							skip_note = used_note,
						},
					},
				},
			}
		end

		local function mode_btn(id, label)
			local on = state.mode == id
			return ui.row {
				grow = true,
				justify = "center",
				msg = { mode = id },
				style = { padding = { x = 6, y = 4 }, radius = 7, background = if on then theme.surface else nil },
				ui.text { label, size = "small", weight = if on then "bold" else nil, tone = if on then nil else "muted" },
			}
		end

		return ui.hsplit {
			id = "host-dock-cols",
			ui.pane {
				size = 180,
				min = 130,
				fixed = true,
				ui.column {
					grow = true,
					gap = "small",
					padding = "small",
					style = { background = theme.sidebar },
					ui.row {
						align = "center",
						shrink = false,
						ui.text { "HOSTS", size = "small", weight = "bold", tone = "muted" },
						ui.spacer(),
						ui.text { `{#order}`, size = "small", tone = "muted" },
					},
					ui.list {
						id = "hd-hosts",
						grow = true,
						count = #order,
						row_height = host_row_height,
						row = render_host_row,
						style = { padding = { bottom = 8 } },
					},
					ui.row {
						msg = { devices_overview = true },
						to = SHEPRD,
						justify = "center",
						style = { padding = { x = 6, y = 5 }, radius = 8, border = "all", border_color = theme.active, background = theme.surface },
						ui.text { "Manage Hosts", size = "small", weight = "semibold" },
					},
				},
			},
			ui.pane {
				min = 180,
				ui.column {
					grow = true,
					gap = "small",
					padding = "small",
					style = { background = theme.sidebar },
					ui.row {
						align = "center",
						gap = "small",
						ui.text { (chosen and chosen.label) or "Host", weight = "bold", truncate = true },
						if chosen then ui.badge { if chosen.connected then "Online" else "Offline" } else false,
						ui.spacer(),
						ui.text { `{#wt_items}`, size = "small", tone = "muted" },
					},
					ui.row {
						gap = "none",
						style = { padding = { x = 2, y = 2 }, radius = 9, background = theme.active },
						mode_btn("all", "All"),
						mode_btn("active", "Active"),
						mode_btn("worktrees", "Worktrees"),
					},
					if chosen and #chosen.backend_list > 1 then (function()
						local chips = {
							ui.row {
								shrink = false,
								msg = { backend = "all" },
								style = {
									padding = { x = 7, y = 2 },
									radius = 999,
									border = "all",
									border_color = if active_backend == "all" then theme.accent else theme.active,
									background = if active_backend == "all" then theme.accent else theme.surface,
								},
								ui.text { "All backends", size = "small", weight = "semibold", style = { color = if active_backend == "all" then theme.on_accent else theme.subtext } },
							},
						}
						for _, b in ipairs(chosen.backend_list) do
							local on = active_backend == b
							table.insert(chips, ui.row {
								shrink = false,
								msg = { backend = b },
								style = {
									padding = { x = 7, y = 2 },
									radius = 999,
									border = "all",
									border_color = if on then theme.accent else theme.active,
									background = if on then theme.accent else theme.surface,
								},
								ui.text { b, size = "small", weight = "semibold", style = { color = if on then theme.on_accent else theme.subtext } },
							})
						end
						return ui.row { scroll = "x", gap = "small", shrink = false, table.unpack(chips) }
					end)() else false,
					ui.list {
						id = "hd-worktrees",
						grow = true,
						count = #wt_items,
						row_height = 84,
						row = render_wt_row,
					},
				},
			},
		}
	end,
}
