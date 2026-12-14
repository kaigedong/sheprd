-- Chrono-River (Concept 06 · Full-Canvas Live Activity Swimlanes)
-- Plots every agent as a horizontal activity lane ending at NOW, highlighting Wait Walls.
-- Clicking any lane opens that agent in the resizable Agent Drawer.

local SHEPRD = "provider:sheprd"
local meta_row = use "sheprd-meta-row"

-- The lift of the selected row, as the Agents panel lifts its selected card.
local LIFT_SHADOW = "0 1px 2px #0000000f, 0 3px 10px #00000014"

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

local function swim_bar(status, state_text, theme)
	local sc = theme.status or {}
	if status == "blocked" then
		return ui.row {
			grow = true,
			gap = "small",
			align = "center",
			ui.row { grow = true, height = 12, style = { radius = 4, background = theme.active } },
			ui.row {
				width = 180, height = 22, shrink = false, align = "center", justify = "center",
				style = { radius = 6, background = sc.blocked or theme.danger or "#dc3545" },
				ui.text { "WAIT WALL · NOW", size = "small", weight = "bold", style = { color = "#ffffff" } },
			},
		}
	elseif status == "working" then
		local lbl = if state_text and state_text ~= "" then `{state_text} → NOW` else "Working live → NOW"
		return ui.row {
			grow = true,
			gap = "small",
			align = "center",
			ui.row { width = 120, height = 12, shrink = false, style = { radius = 4, background = theme.active } },
			ui.row {
				grow = true, height = 22, align = "center",
				style = { radius = 6, padding = { x = 10, y = 0 }, background = sc.working or theme.warning or "#c98a00" },
				ui.text { lbl, size = "small", weight = "bold", style = { color = "#ffffff" }, truncate = true },
			},
		}
	elseif status == "done" then
		return ui.row {
			grow = true,
			gap = "small",
			align = "center",
			ui.row {
				width = 220, height = 20, shrink = false, align = "center",
				style = { radius = 6, padding = { x = 10, y = 0 }, background = sc.done or theme.success or "#0d9488" },
				ui.text { "✓ Completed", size = "small", weight = "semibold", style = { color = "#ffffff" } },
			},
			ui.row { grow = true, height = 10, style = { radius = 4, background = theme.active, opacity = 0.5 } },
		}
	end
	return ui.row {
		grow = true,
		gap = "small",
		align = "center",
		ui.row { grow = true, height = 10, style = { radius = 4, background = theme.active, opacity = 0.4 } },
		ui.text { "idle", size = "small", tone = "muted" },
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

		local lanes = {}
		for _, a in sheprd.agents or {} do
			local ws = ws_by[`{a.endpoint or "local"}/{a.workspace or ""}`]
			local title, used_note = smart_agent_title(a, ws)
			table.insert(lanes, ui.row {
				align = "center",
				gap = "normal",
				shrink = false,
				cursor = "pointer",
				msg = { open_agent = { pane = a.pane, endpoint = a.endpoint } },
				style = {
					padding = { x = 14, y = 8 },
					background = if a.focused then theme.background else nil,
					shadow = if a.focused then LIFT_SHADOW else nil,
					border = "bottom",
					border_color = theme.active,
				},
				ui.column {
					width = 300,
					shrink = false,
					gap = "none",
					ui.row {
						align = "center",
						gap = "small",
						ui.row { grow = true, ui.text { title, size = "small", weight = "bold", truncate = true } },
						if ws and ws.pr then ui.text { ws.pr, size = "small", weight = "semibold", style = { color = ws.pr_color or theme.success } } else false,
					},
					ui.row {
						align = "center",
						gap = "small",
						style = { padding = { top = 2 } },
						ui.text { (ws and ws.project_name) or a.project_name or (ws and ws.repo) or "Workspace", size = "small", weight = "semibold", tone = "muted" },
						ui.row {
							grow = true,
							meta_row {
								ws = ws,
								agent = a,
								multi = sheprd.multi == true,
								theme = theme,
								show_pr = false,
								skip_note = used_note,
							},
						},
					},
				},
				swim_bar(a.status or "idle", a.state, theme),
			})
		end

		return ui.column {
			grow = true,
			gap = "none",
			style = { background = theme.background },
			ui.row {
				align = "center",
				gap = "small",
				shrink = false,
				style = { padding = { x = 14, y = 8 }, border = "bottom", border_color = theme.active, background = theme.sidebar },
				ui.row { width = 300, shrink = false, ui.text { "CHRONO-RIVER · SWIMLANES", weight = "bold" } },
				ui.text { "-60m", size = "small", tone = "muted" },
				ui.spacer(),
				ui.text { "-30m", size = "small", tone = "muted" },
				ui.spacer(),
				ui.text { "-10m", size = "small", tone = "muted" },
				ui.spacer(),
				ui.text { "● NOW", size = "small", weight = "bold", style = { color = theme.danger or "#dc3545" } },
			},
			ui.column { grow = true, scroll = true, gap = "none", table.unpack(lanes) },
		}
	end,
}
