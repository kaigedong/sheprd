-- War Room Grid (Concept 02 · Full-Canvas Live Multi-Worktree Mosaic)
-- Owns the full window by default in a bold 3-column bento across your entire fleet.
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

return mod {
	init = function(previous)
		return {
			active = previous and previous.active or false,
			filter = previous and previous.filter or "all",
			cols = previous and previous.cols or 3,
		}
	end,

	update = function(state, msg)
		if type(msg) ~= "table" then return end
		if msg.active ~= nil then
			state.active = msg.active == true
		elseif msg.filter then
			state.filter = msg.filter
		elseif msg.cols then
			state.cols = msg.cols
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

		local counts = { all = 0, active = 0, blocked = 0, working = 0 }
		local tiles = {}
		for _, a in sheprd.agents or {} do
			counts.all += 1
			local is_blocked = a.status == "blocked"
			local is_working = a.status == "working"
			local is_active = is_blocked or is_working or a.unread or a.status == "done"
			if is_blocked then counts.blocked += 1 end
			if is_working then counts.working += 1 end
			if is_active then counts.active += 1 end

			local keep = state.filter == "all"
				or (state.filter == "active" and is_active)
				or (state.filter == "working" and is_working)
				or (state.filter == "blocked" and is_blocked)
			if keep then
				local ws = ws_by[`{a.endpoint or "local"}/{a.workspace or ""}`]
				local title, used_note = smart_agent_title(a, ws)
				local st_col = (theme.status and theme.status[a.status]) or theme.muted
				table.insert(tiles, agent_card {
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
						ui.row { grow = true, ui.text { title, weight = "bold", truncate = true } },
						if ws and ws.pr then ui.text { ws.pr, size = "small", weight = "semibold", style = { color = ws.pr_color or theme.success } } else false,
					},
					ui.row {
						align = "center",
						gap = "small",
						ui.text { (ws and ws.project_name) or a.project_name or (ws and ws.repo) or "Workspace", size = "small", weight = "semibold", tone = "muted", truncate = true },
						ui.text { "·", size = "small", tone = "muted" },
						ui.text { a.state or a.status or "idle", size = "small", weight = "semibold", style = { color = st_col }, truncate = true },
					},
					meta_row {
						ws = ws,
						agent = a,
						multi = sheprd.multi == true,
						theme = theme,
						show_pr = false,
						skip_note = used_note,
					},
				})
			end
		end

		local cols = state.cols or 3
		local rows = {}
		local i = 1
		while i <= #tiles do
			local row_items = {}
			for c = 0, cols - 1 do
				table.insert(row_items, tiles[i + c] or ui.row { grow = true })
			end
			table.insert(rows, ui.row { gap = "normal", shrink = false, table.unpack(row_items) })
			i += cols
		end

		local function fbtn(id, lbl)
			local on = state.filter == id
			return ui.row {
				shrink = false,
				cursor = "pointer",
				msg = { filter = id },
				style = { padding = { x = 9, y = 4 }, radius = 7, background = if on then theme.accent else theme.surface, border = "all", border_color = if on then theme.accent else theme.active },
				ui.text { lbl, size = "small", weight = "semibold", style = { color = if on then theme.on_accent else theme.foreground } },
			}
		end

		local function cbtn(n)
			local on = cols == n
			return ui.row {
				shrink = false,
				cursor = "pointer",
				msg = { cols = n },
				style = { padding = { x = 7, y = 4 }, radius = 6, background = if on then theme.active else theme.surface, border = "all", border_color = if on then theme.accent else theme.active },
				ui.text { `{n} col`, size = "small", weight = if on then "bold" else nil },
			}
		end

		return ui.column {
			grow = true,
			gap = "small",
			padding = "normal",
			style = { background = theme.background },
			ui.row {
				align = "center",
				gap = "small",
				shrink = false,
				ui.text { "WAR ROOM", weight = "bold" },
				ui.badge { `{counts.all} agents` },
				if counts.working > 0 then ui.badge { `{counts.working} working` } else false,
				if counts.blocked > 0 then ui.badge { `{counts.blocked} blocked` } else false,
				ui.spacer(),
			},
			ui.row {
				align = "center",
				gap = "small",
				scroll = "x",
				shrink = false,
				fbtn("all", "All"),
				fbtn("active", `Active ({counts.active})`),
				fbtn("working", `Working ({counts.working})`),
				fbtn("blocked", `Blocked ({counts.blocked})`),
				ui.row { width = 1, height = 16, shrink = false, style = { background = theme.active, margin = { x = 2 } } },
				cbtn(1),
				cbtn(2),
				cbtn(3),
				cbtn(4),
			},
			ui.column { grow = true, scroll = true, gap = "normal", style = { padding = { bottom = 8 } }, table.unpack(rows) },
		}
	end,
}
