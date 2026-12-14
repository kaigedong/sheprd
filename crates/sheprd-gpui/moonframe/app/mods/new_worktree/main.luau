-- The new worktree window, drawn here rather than by Sheprd, so changing it
-- needs no rebuild: in `just run-moonframe` saving this file reloads it, and
-- a copy in ~/.config/sheprd/mods/new_worktree changes it in any build.
--
-- Sheprd keeps the dialog's state and creates the worktree; it publishes
-- what to show as `app.sheprd_new_worktree` (nil while closed) and takes
-- each edit as `{ new_worktree = what, ... }` sent to `provider:sheprd`
-- (see src/luau_window/new_worktree.rs). All tabs share the same window.
-- Sheprd draws the search field and virtual list inside the listing tabs.
--
-- Two columns, so it never scrolls: what the checkout is for on the left
-- (name, first prompt, agent), where it is made on the right (host, branch,
-- base, backend).

local SHEPRD = "provider:sheprd"
local WINDOW = "new_worktree"
local SIZE = { width = 720, height = 500 }
local WHERE = 250

local function send(what: string, extra: { [string]: any }?)
	local msg = { new_worktree = what }
	for key, value in extra or {} do
		msg[key] = value
	end
	return msg
end

local shortcuts = {
	escape = send("cancel"),
	["cmd-enter"] = send("submit"),
	["ctrl-enter"] = send("submit"),
}

local function caption(text: string)
	return ui.text { text, size = "small", tone = "muted" }
end

-- A pill that sends `msg` to Sheprd, marked when `on`.
local function pill(label: string, on: boolean, enabled: boolean, msg: any, theme: any, hint: string?)
	return ui.row {
		align = "center", shrink = false, tooltip = hint,
		cursor = if enabled then "pointer" else nil,
		msg = if enabled then msg else nil, to = if enabled then SHEPRD else nil,
		style = {
			padding = { x = 8, y = 3 }, radius = 6, border = "all",
			border_color = if on then theme.accent else theme.active,
			background = if on then theme.active else nil,
			opacity = if enabled or on then 1 else 0.45,
		},
		ui.text { label, size = "small" },
	}
end

local function meter(host: any, theme: any)
	local width = 24
	local color = theme.success
	if host.level == "warn" then
		color = theme.warning
	elseif host.level == "critical" then
		color = theme.danger
	end
	return ui.row {
		width = width, height = 4, shrink = false,
		style = { radius = 999, background = theme.active },
		if host.cpu then ui.row {
			width = math.max(1, math.floor(width * host.cpu)), height = 4,
			style = { radius = 999, background = color },
		} else false,
	}
end

local function host_row(host: any, theme: any)
	local enabled = host.online and not host.fixed
	return ui.row {
		class = "nw-host", align = "center", gap = "small", height = 26, shrink = false,
		cursor = if enabled then "pointer" else nil,
		-- A new machine a cloud provider makes has an index, not an id.
		msg = if not enabled then nil
			elseif host.sandbox ~= nil then send("sandbox", { index = host.sandbox })
			else send("host", { id = host.id }),
		to = if enabled then SHEPRD else nil,
		style = {
			padding = { x = 6 }, radius = 6,
			border = if host.picked then "all" else nil,
			border_color = if host.picked then theme.accent else nil,
			background = if host.picked then theme.active else nil,
			opacity = if host.online then 1 else 0.45,
		},
		ui.icon { if host.picked then "circle-dot" else "circle", size = "small", tone = if host.picked then nil else "muted" },
		ui.row { grow = true, ui.text { host.label, truncate = true } },
		if host.tag and not host.picked then ui.text { host.tag, size = "small", tone = "muted" } else false,
		if not host.fixed then meter(host, theme) else false,
		ui.row { width = 18, shrink = false, justify = "end", ui.text { host.spare or "", size = "small", tone = "muted" } },
	}
end

local function where(nw: any, theme: any)
	local hosts = nw.hosts
	if not hosts then
		return false
	end
	local rows = { gap = "none" }
	for _, host in hosts.rows do
		table.insert(rows, host_row(host, theme))
	end
	if hosts.more then
		local rest = { gap = "none" }
		for _, host in hosts.rest do
			table.insert(rest, host_row(host, theme))
		end
		table.insert(rows, ui.popover {
			open = hosts.open, dismiss = send("more_hosts"), to = SHEPRD,
			side = "bottom", align = "start", width = WHERE, gap = 4,
			content = ui.column {
				height = math.min(208, #hosts.rest * 26 + 10), scroll = true,
				style = { padding = 4, radius = 8, background = "card", border = "all", border_color = theme.active },
				ui.column(rest),
			},
			ui.row {
				align = "center", gap = "small", height = 24, cursor = "pointer",
				msg = send("more_hosts"), to = SHEPRD,
				style = { padding = { x = 6 } },
				ui.row { grow = true, ui.text { hosts.more, size = "small", tone = "muted" } },
				ui.icon { if hosts.open then "chevron-up" else "chevron-down", size = "small", tone = "muted" },
			},
		})
	end
	return ui.column {
		gap = "small",
		caption(nw.captions["where"]),
		ui.column(rows),
	}
end

local function base(nw: any, theme: any)
	local picked = nw.base
	local rows = { gap = "none", style = { padding = 4, radius = 8, background = theme.surface, border = "all", border_color = theme.active } }
	for _, row in picked.rows do
		table.insert(rows, ui.row {
			class = "nw-host", align = "center", gap = "small", height = 24, cursor = "pointer",
			msg = send("base", { index = row.index }), to = SHEPRD,
			style = { padding = { x = 6 }, radius = 4, background = if row.chosen then theme.active else nil },
			ui.row { grow = true, ui.text { row.label, truncate = true } },
			if row.commit then ui.text { row.commit, size = "small", tone = "muted", style = { font = "mono" } } else false,
		})
	end
	return ui.column {
		gap = "small",
		caption(nw.captions.base),
		ui.popover {
			open = picked.open,
			dismiss = send("base_list"), to = SHEPRD,
			side = "bottom", align = "start", gap = 4, width = WHERE,
			content = ui.column { scroll = true, height = 220, ui.column(rows) },
			ui.row {
				align = "center", gap = "small", height = 28,
				cursor = if picked.enabled then "pointer" else nil,
				msg = if picked.enabled then send("base_list") else nil,
				to = if picked.enabled then SHEPRD else nil,
				style = {
					padding = { x = 8 }, radius = 6, border = "all", border_color = theme.active,
					opacity = if picked.enabled then 1 else 0.45,
				},
				ui.row { grow = true, ui.text { picked.label, truncate = true } },
				if picked.commit then ui.text { picked.commit, size = "small", tone = "muted", style = { font = "mono" } } else false,
				ui.icon { "chevron-down", size = "small", tone = "muted" },
			},
		},
		if picked.note then ui.text { picked.note, size = "small", tone = "muted" } else false,
	}
end

local function backends(nw: any, theme: any)
	local row = { wrap = true, gap = "small" }
	for _, backend in nw.backends do
		table.insert(row, pill(backend.label, backend.on, backend.enabled, send("backend", { key = backend.key }), theme))
	end
	local hint = nw.backend_hint or nw.t3_note
	return ui.column {
		gap = "small",
		caption(nw.captions.backend),
		ui.row(row),
		if hint then caption(hint) else false,
	}
end

local function tiles(line: any, theme: any)
	local row = { align = "center", gap = "small", wrap = true }
	table.insert(row, ui.row { width = 64, shrink = false, ui.text { line.label, size = "small", tone = "muted" } })
	for _, tile in line.tiles do
		table.insert(row, ui.row {
			width = 30, height = 30, shrink = false, align = "center", justify = "center",
			cursor = "pointer", tooltip = tile.label,
			msg = send("landing", { key = tile.key }), to = SHEPRD,
			style = {
				radius = 6, border = "all",
				border_color = if tile.on then theme.accent else theme.active,
				background = if tile.on then theme.active else nil,
			},
			ui.icon { tile.icon or "terminal", size = "large", tone = if tile.on then nil else "muted" },
		})
	end
	return ui.row(row)
end

local function landing(nw: any, theme: any)
	local picked = nw.landing
	if not picked then
		return false
	end
	return ui.column {
		gap = "small",
		tiles(picked.terminal, theme),
		if picked.chat then tiles(picked.chat, theme) else false,
	}
end

local function tabs(nw: any, theme: any)
	local row = { align = "center", gap = "small" }
	for _, tab in nw.tabs do
		local label = tab.label
		if tab.count then
			label = label .. "  " .. tostring(tab.count)
		end
		table.insert(row, pill(label, tab.selected, tab.enabled and (not tab.selected or nw.review ~= nil), send("tab", { key = tab.key }), theme, tab.hint))
	end
	return ui.row(row)
end

local function source(nw: any, theme: any)
	local review = nw.review
	if not review then
		return where(nw, theme)
	end
	return ui.column {
		gap = "small",
		caption(nw.captions.source),
		ui.row {
			class = "nw-host", align = "center", gap = "small", height = 28,
			cursor = "pointer", tooltip = review.label,
			msg = send("tab", { key = review.key }), to = SHEPRD,
			style = { padding = { x = 8 }, radius = 6, border = "all", border_color = theme.active },
			ui.icon { "chevron-left", size = "small", tone = "muted" },
			ui.row { grow = true, ui.text { review.label, truncate = true } },
			caption(nw.captions.back),
		},
	}
end

local function form(nw: any, theme: any, session: number, typed: boolean)
	local editable = not nw.review or nw.review.editable
	local left = if nw.review and nw.review.shell_only then ui.column {
		grow = true, caption(nw.review.shell_only),
	} else ui.column {
		grow = true, gap = "small",
		caption(nw.captions.name),
		ui.input {
			id = (if nw.review then "nw-review-name-" else "nw-name-") .. tostring(session),
			value = nw.name.value,
			placeholder = nw.name.placeholder,
			change = send("name"), to = SHEPRD,
			submit = send("submit"), keys = shortcuts,
		},
		caption(nw.captions.prompt),
		ui.input {
			id = "nw-prompt-" .. tostring(session),
			multiline = true, grow = true, focus = true,
			placeholder = nw.prompt.placeholder,
			enter = "submit",
			change = { prompt = true, session = session },
			submit = send("submit"), keys = shortcuts,
		},
		-- Kept as a line either way, so the field never jumps.
		ui.row { height = 18, shrink = false,
			if typed and nw.prompt.unasked then ui.text { nw.prompt.unasked, size = "small", tone = "muted", truncate = true } else false,
		},
		landing(nw, theme),
	}
	local right = ui.column {
		width = WHERE, shrink = false, gap = "normal",
		source(nw, theme),
		ui.column {
			gap = "small",
			caption(nw.captions.branch),
			if editable then ui.input {
				id = "nw-branch-" .. tostring(session),
				value = nw.branch.value, caret = "end", mono = true,
				change = send("branch"), to = SHEPRD,
				submit = send("submit"), keys = shortcuts,
			} else ui.row {
				height = 28, align = "center", tooltip = nw.branch.value,
				ui.text { nw.branch.value, truncate = true, style = { font = "mono" } },
			},
		},
		if editable then base(nw, theme) else false,
		backends(nw, theme),
	}
	return ui.row {
		grow = true, gap = "large",
		style = { padding = { x = 16, y = 12 } },
		left,
		right,
	}
end

local function footer_button(label: string, primary: boolean, enabled: boolean, theme: any)
	return ui.row {
		class = if enabled then (if primary then "nw-submit" else "nw-cancel") else nil,
		align = "center", justify = "center", height = 40, shrink = false,
		accessibility_label = label,
		cursor = if enabled then "pointer" else nil,
		msg = if enabled then send(if primary then "submit" else "cancel") else nil,
		to = if enabled then SHEPRD else nil,
		style = {
			padding = { x = if primary then 24 else 16 }, radius = 8,
			background = if primary then theme.accent else nil,
			opacity = if enabled then 1 else 0.5,
		},
		ui.text {
			label, size = "large", weight = "semibold",
			style = { color = if primary then theme.on_accent else theme.foreground },
		},
	}
end

return mod {
	styles = {
		[".nw-submit:hover"] = { opacity = 0.85 },
		[".nw-cancel:hover"] = { background = "secondary" },
	},
	title = "New worktree",
	window = { size = SIZE, min_size = SIZE },
	subscribe = { "provider/sheprd_new_worktree" },
	-- Nothing is kept across launches: a dialog's session id is only
	-- unique within one, so a prompt kept from before could match a new one.
	init = function()
		return { session = nil, prompt = "" }
	end,

	update = function(state, msg)
		if type(msg) ~= "table" then
			return
		end
		if msg.topic == "provider/sheprd_new_worktree" then
			-- Edits and host refreshes must not raise a window behind another.
			local session = msg.value and msg.value.session
			local raise = msg.value and msg.value.raise
			if session == state.session and raise == state.raise then
				return
			end
			if session ~= state.session then
				state.session = session
				state.prompt = ""
			end
			state.raise = raise
			return state, { { to = "app:window", msg = if session then { open = WINDOW } else { close = WINDOW } } }
		end
		if msg.closed then
			if msg.closed == state.session then
				return state, { { to = SHEPRD, msg = send("cancel") } }
			end
			return
		end
		-- The prompt is kept here too, so the button can say it sends it.
		if msg.prompt ~= nil and msg.session == state.session then
			state.prompt = msg.value or ""
			return state, { { to = SHEPRD, msg = send("prompt", { value = state.prompt }) } }
		end
		-- The prompt field's Enter comes here with its edits; Sheprd creates.
		if msg.new_worktree ~= nil then
			return state, { { to = SHEPRD, msg = msg } }
		end
	end,

	view = function(state, app)
		local nw = app and app.sheprd_new_worktree
		if not nw then
			return ui.row { width = 0, height = 0 }
		end
		local theme = app.sheprd_theme or {}
		local session = nw.session
		local typed = state.session == session and (state.prompt or "") ~= ""
		local sends = typed and nw.prompt.unasked == nil and not (nw.review and nw.review.shell_only)
		local footer = ui.row {
			align = "center", gap = "small", shrink = false,
			style = { padding = { x = 16, y = 12 }, border = "top", border_color = theme.active },
			if nw.listing then ui.row { grow = true, ui.text { nw.captions.choose, size = "small", tone = "muted", truncate = true } }
				else ui.row { grow = true, tooltip = nw.creates, ui.text { nw.folder, size = "small", tone = "muted", truncate = true } },
			footer_button(nw.captions.cancel, false, true, theme),
			if not nw.listing then footer_button(
				if nw.waiting then nw.waiting elseif sends then nw.create_send else nw.create,
				true, nw.armed, theme
			) else false,
		}
		return ui.column {
			gap = "none", grow = true, style = { background = "card" },
			keys = shortcuts,
			ui.row {
				width = 0, height = 0, shrink = false,
				ui.view { name = "worktree_window", id = "lifecycle", props = session },
			},
			ui.row {
				align = "center", gap = "normal", shrink = false,
				style = { padding = { x = 16, y = 12 }, border = "bottom", border_color = theme.active },
				ui.icon { "plus", tone = "muted" },
				ui.column {
					gap = "none", grow = true,
					ui.text { nw.title, weight = "semibold", size = "title" },
					ui.text { nw.repo, size = "small", tone = "muted", truncate = true },
				},
				tabs(nw, theme),
			},
			if nw.listing then ui.view {
				name = "sheprd", id = "worktree_listing", props = { region = "worktree_listing" },
			} else form(nw, theme, session, typed),
			if not nw.listing and nw.error then ui.text { nw.error, size = "small", style = { color = theme.danger, padding = { x = 16 } } } else false,
			footer,
		}
	end,
}
