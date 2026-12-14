-- Project Dock (Inspired by Finder Columns & Conductor — Merges 07 + 15)
-- Column 1: Projects & Local/Worktrees switch with attention counts
-- Column 2: Clean flat Worktree Deck for ONLY the chosen project (diff, PR, git divergence)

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
	-- Random worktree slug with no active task/issue/note: mark quiet so it's muted & smaller
	return ws.label or "worktree", false, true
end

local function collect_projects(sheprd)
	local by_proj = {}
	local order = {}
	for _, ws in sheprd.workspaces or {} do
		local id = ws.project_id or ws.repo or "Other"
		local name = ws.project_name or ws.repo or "Other"
		if not by_proj[id] then
			by_proj[id] = {
				id = id,
				name = name,
				color = ws.repo_tile and ws.repo_tile.background or nil,
				items = {},
				host_set = {},
				host_list = {},
				backend_set = {},
				backend_list = {},
				blocked = 0,
				working = 0,
				done = 0,
			}
			table.insert(order, id)
		end
		local p = by_proj[id]
		table.insert(p.items, ws)
		local host = ws.host or ws.endpoint or "Local"
		if not p.host_set[host] then
			p.host_set[host] = true
			table.insert(p.host_list, host)
		end
		local b = ws.backend_label
		if type(b) == "string" and b ~= "" and not p.backend_set[b] then
			p.backend_set[b] = true
			table.insert(p.backend_list, b)
		end
		if ws.agent_status == "blocked" then p.blocked += 1
		elseif ws.agent_status == "working" then p.working += 1
		elseif ws.agent_status == "done" then p.done += 1
		end
	end
	return by_proj, order
end

return mod {
	init = function(previous)
		return {
			active = previous and previous.active or false,
			project = previous and previous.project or nil,
			mode = previous and previous.mode or "all", -- "all" | "worktrees" | "local"
			host = previous and previous.host or "all",
		}
	end,

	update = function(state, msg)
		if type(msg) ~= "table" then return end
		if msg.active ~= nil then state.active = msg.active == true
		elseif msg.project then
			state.project = msg.project
			state.host = "all"
		elseif msg.mode then state.mode = msg.mode
		elseif msg.host then state.host = msg.host
		end
	end,

	view = function(state, app)
		if not state.active then return ui.column {} end
		local sheprd = app.sheprd or { workspaces = {}, devices = {} }
		local theme = app.sheprd_theme or {}
		local by_proj, order = collect_projects(sheprd)
		local focused_proj = nil
		for _, ws in sheprd.workspaces or {} do
			local pid = ws.project_id or ws.repo or "Other"
			if ws.focused and by_proj[pid] then
				focused_proj = pid
				break
			end
		end
		local active_proj = if state.project and by_proj[state.project] then state.project else (focused_proj or order[1])

		local function render_proj_row(i)
			local id = order[i]
			local p = by_proj[id]
			local sel = id == active_proj
			local backends_tag = if #p.backend_list > 1 then table.concat(p.backend_list, "·") else nil
			return ui.column {
				key = `proj_{i}`,
				grow = true,
				gap = "none",
				style = { padding = { bottom = 6 } },
				ui.column {
					grow = true,
					gap = "none",
					msg = { project = id },
					style = {
						padding = { x = 9, y = 8 },
						radius = 10,
						background = if sel then theme.background elseif theme.foreground then `{theme.foreground}0d` else theme.surface,
						shadow = if sel then LIFT_SHADOW else nil,
					},
					ui.row {
						align = "center",
						gap = "small",
						if p.color then ui.row { width = 8, height = 8, shrink = false, style = { radius = 2, background = p.color } } else false,
						ui.text { p.name, weight = "bold", truncate = true },
					},
					ui.row {
						gap = "small",
						style = { padding = { top = 4 } },
						ui.text { `{#p.items} wt`, size = "small", tone = "muted" },
						if #p.host_list > 1 then ui.text { `{#p.host_list}h`, size = "small", tone = "muted" } else false,
						if backends_tag then ui.text { backends_tag, size = "small", tone = "muted" } else false,
						if p.blocked > 0 then ui.text { `{p.blocked} blocked`, size = "small", weight = "bold", style = { color = theme.danger } } else false,
						if p.working > 0 then ui.text { `{p.working} live`, size = "small", weight = "semibold", style = { color = theme.warning } } else false,
						if p.done > 0 then ui.text { `{p.done} done`, size = "small", style = { color = theme.success } } else false,
					},
				},
			}
		end

		local agents_by_ws = index_agents(sheprd)
		local wt_items = {}
		local chosen = active_proj and by_proj[active_proj]
		local active_host = if chosen and state.host ~= "all" and chosen.host_set[state.host] then state.host else "all"
		if chosen then
			for _, ws in ipairs(chosen.items) do
				local ws_host = ws.host or ws.endpoint or "Local"
				local keep = (state.mode == "all"
					or (state.mode == "worktrees" and ws.linked == true)
					or (state.mode == "local" and not ws.linked))
					and (active_host == "all" or ws_host == active_host)
				if keep then
					table.insert(wt_items, ws)
				end
			end
		end

		local function render_wt_row(i)
			local ws = wt_items[i]
			local ag = agents_by_ws[`{ws.endpoint or "local"}/{ws.id}`]
			local primary_agent = ag and ag.primary
			local title, used_note, is_quiet = smart_ws_title(ws, primary_agent)
			return ui.column {
				key = `wt_{i}`,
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
					msg = { focus_workspace = ws.id, endpoint = ws.endpoint },
					to = SHEPRD,
					context = { menu = "workspace", workspace = ws.id, endpoint = ws.endpoint },
					ui.row {
						align = "center",
						gap = "small",
						ui.row {
							grow = true,
							ui.text {
								title,
								size = if is_quiet then "small" else nil,
								weight = if is_quiet then "medium" else "bold",
								tone = if is_quiet then "muted" else nil,
								truncate = true,
							},
						},
						if ag and ag.count > 1 then ui.text { `{ag.count}×`, size = "small", tone = "muted" } else false,
						if ws.pr then ui.text { ws.pr, size = "small", weight = "semibold", style = { color = ws.pr_color or theme.success } } else false,
					},
					ui.row {
						style = { padding = { top = 3 } },
						meta_row {
							ws = ws,
							agent = primary_agent,
							multi = sheprd.multi == true,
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
			id = "project-dock-cols",
			-- Col 1: Projects (resizable!)
			ui.pane {
				size = 170,
				min = 120,
				fixed = true,
				ui.column {
					grow = true,
					gap = "small",
					padding = "small",
					style = { background = theme.sidebar },
					ui.text { "PROJECTS", size = "small", weight = "bold", tone = "muted" },
					ui.list {
						id = "pd-projects",
						grow = true,
						count = #order,
						row_height = 64,
						row = render_proj_row,
						style = { padding = { bottom = 8 } },
					},
					ui.row {
						msg = { command = "new_worktree" },
						to = SHEPRD,
						justify = "center",
						style = { padding = { x = 6, y = 5 }, radius = 8, background = theme.accent },
						ui.text { "+ New Worktree", size = "small", weight = "bold", style = { color = theme.on_accent } },
					},
				},
			},
			-- Col 2: Flat Worktree Deck for chosen project (grows smoothly as you resize!)
			ui.pane {
				min = 180,
				ui.column {
					grow = true,
					gap = "small",
					padding = "small",
					style = { background = theme.sidebar },
					ui.row {
						align = "center",
						ui.text { (chosen and chosen.name) or "Worktrees", weight = "bold", truncate = true },
						ui.spacer(),
						ui.text { `{#wt_items}`, size = "small", tone = "muted" },
					},
					ui.row {
						gap = "none",
						style = { padding = { x = 2, y = 2 }, radius = 9, background = theme.active },
						mode_btn("all", "All"),
						mode_btn("worktrees", "Worktrees"),
						mode_btn("local", "Local"),
					},
					if chosen and #chosen.host_list > 1 then (function()
						local host_chips = {
							ui.row {
								shrink = false,
								msg = { host = "all" },
								style = {
									padding = { x = 7, y = 2 },
									radius = 999,
									border = "all",
									border_color = if active_host == "all" then theme.accent else theme.active,
									background = if active_host == "all" then theme.accent else theme.surface,
								},
								ui.text { "All hosts", size = "small", weight = "semibold", style = { color = if active_host == "all" then theme.on_accent else theme.subtext } },
							},
						}
						for _, h in ipairs(chosen.host_list) do
							local on = active_host == h
							table.insert(host_chips, ui.row {
								shrink = false,
								msg = { host = h },
								style = {
									padding = { x = 7, y = 2 },
									radius = 999,
									border = "all",
									border_color = if on then theme.accent else theme.active,
									background = if on then theme.accent else theme.surface,
								},
								ui.text { h, size = "small", weight = "semibold", style = { color = if on then theme.on_accent else theme.subtext } },
							})
						end
						return ui.row { scroll = "x", gap = "small", shrink = false, table.unpack(host_chips) }
					end)() else false,
					ui.list {
						id = "pd-worktrees",
						grow = true,
						count = #wt_items,
						row_height = 68,
						row = render_wt_row,
					},
				},
			},
		}
	end,
}
