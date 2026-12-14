-- A host picker: a pill naming the host a list shows ("All hosts" or one
-- host), which opens a menu of every host with its agent count.

type Host = { id: string, label: string, count: number? }

type Props = {
	hosts: { Host },
	selected: string?,
	open: boolean?,
	total: number?,
	theme: any,
}

local function menu_row(label: string, count: number?, on: boolean, msg: any, theme: any)
	return ui.row {
		align = "center",
		gap = "small",
		shrink = false,
		cursor = "pointer",
		msg = msg,
		style = { padding = { x = 8, y = 5 }, radius = 6, background = if on then theme.active else nil },
		ui.row {
			width = 12,
			shrink = false,
			if on then ui.icon { "check", size = "small", style = { color = theme.accent } } else false,
		},
		ui.row { grow = true, ui.text { label, size = "small", weight = if on then "semibold" else nil, truncate = true } },
		if count then ui.text { tostring(count), size = "small", tone = "muted" } else false,
	}
end

return component {
	title = "Sheprd Host Filter",
	category = "Sheprd",
	icon = "server",
	description = "A pill naming the host a list is narrowed to, opening a menu of every host and its agent count.",
	when = "At the top left of an agent list that mixes hosts, to show one host's agents.",
	props = {
		["hosts"] = "the hosts to pick from: `{ id, label, count }`",
		["selected"] = "the picked host's id, or \"all\"",
		["open"] = "whether the menu is open",
		["total"] = "the agent count beside \"All hosts\"",
		["theme"] = "`app.sheprd_theme`, for the colors",
	},
	example = { hosts = { { id = "local", label = "Local", count = 3 }, { id = "ssh:m4max", label = "m4max", count = 2 } }, selected = "all", theme = {} },

	build = function(props: Props)
		local theme = props.theme or {}
		local selected = props.selected or "all"
		local current = "All hosts"
		local rows = { menu_row("All hosts", props.total, selected == "all", { set_host = "all" }, theme) }
		for _, host in ipairs(props.hosts or {}) do
			if host.id == selected then
				current = host.label
			end
			table.insert(rows, menu_row(host.label, host.count, host.id == selected, { set_host = host.id }, theme))
		end
		local narrowed = selected ~= "all"
		return ui.popover {
			open = props.open == true,
			dismiss = { close_host_menu = true },
			side = "bottom",
			align = "start",
			gap = 4,
			width = 200,
			keys = { escape = { close_host_menu = true } },
			content = ui.column {
				gap = "none",
				style = { padding = { x = 4, y = 4 }, radius = 9, background = theme.surface, border = "all", border_color = theme.active },
				table.unpack(rows),
			},
			ui.row {
				class = "mf-chip",
				align = "center",
				gap = "small",
				shrink = false,
				cursor = "pointer",
				msg = { toggle_host_menu = true },
				tooltip = "Show one host's agents",
				style = {
					padding = { x = 7, y = 4 },
					radius = 7,
					border = "all",
					border_color = if narrowed then theme.accent else theme.active,
					background = if narrowed then theme.accent else theme.surface,
				},
				ui.icon { "server", size = "small", style = { color = if narrowed then theme.on_accent else theme.muted } },
				ui.text { current, size = "small", weight = "semibold", truncate = true, style = { color = if narrowed then theme.on_accent else theme.foreground } },
				ui.icon { "chevron-down", size = "small", style = { color = if narrowed then theme.on_accent else theme.muted } },
			},
		}
	end,
}
