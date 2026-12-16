-- The shared Spaces list and a local project-group view, owned by layouts that
-- mount the `worktrees` sidebar (Classic, Three-Pane, and custom layouts using
-- Worktrees). Switching to a layout without `worktrees` (such as Settled Stream
-- or Project Dock) hides this header and switcher automatically.
local SHEPRD = "provider:sheprd"

local function icon_btn(icon_name: string, tooltip: string, msg: any, to: string?, color: any?)
	return ui.row {
		class = "mf-spaces-tool",
		width = 22,
		height = 22,
		shrink = false,
		align = "center",
		justify = "center",
		cursor = "pointer",
		tooltip = tooltip,
		msg = msg,
		to = to,
		ui.icon { icon_name, size = "small", style = if color then { color = color } else nil },
	}
end

local function text_button(text: string, message: any, to: string?)
	return ui.row {
		class = "mf-spaces-tool",
		align = "center",
		padding = "small",
		cursor = "pointer",
		msg = message,
		to = to,
		ui.text { text, size = "small", truncate = true },
	}
end

local function popover_section_label(text: string)
	return ui.row {
		shrink = false,
		style = { padding = { left = 8, right = 8, top = 5, bottom = 3 } },
		ui.text { text, size = "small", weight = "bold", tone = "muted" },
	}
end

local function popover_option(props: {
	icon: string?,
	title: string,
	desc: string,
	badge: string?,
	selected: boolean,
	msg: any,
	theme: any,
})
	local theme = props.theme or {}
	return ui.row {
		class = "mf-spaces-item",
		align = "start",
		gap = "small",
		shrink = false,
		cursor = "pointer",
		msg = props.msg,
		style = {
			padding = { x = 8, y = 6 },
			radius = 6,
			background = if props.selected then theme.active else nil,
		},
		ui.row {
			width = 14,
			height = 16,
			shrink = false,
			align = "center",
			justify = "center",
			if props.icon then ui.icon {
				props.icon,
				size = "small",
				style = { color = if props.selected then theme.accent else theme.muted },
			} else false,
		},
		ui.column {
			grow = true,
			gap = "none",
			ui.row {
				align = "center",
				gap = "small",
				ui.text {
					props.title,
					size = "small",
					weight = if props.selected then "bold" else "semibold",
					truncate = true,
				},
				ui.spacer(),
				if props.badge then ui.row {
					shrink = false,
					style = {
						padding = { x = 5, y = 1 },
						radius = 4,
						background = theme.sidebar,
					},
					ui.text { props.badge, size = "small", tone = "muted" },
				} else false,
			},
			ui.text { props.desc, size = "small", tone = "muted", truncate = true },
		},
	}
end

local function label(labels: any, key: string, fallback: string): string
	local value = labels and labels[key]
	return if type(value) == "string" and value ~= "" then value else fallback
end

local function section(group, members, rows, mains, theme, labels)
	local id = if group then group.id else true
	table.insert(rows, ui.row {
		align = "center", gap = "small", accept = { drop = id },
		style = { padding = { x = 6, y = 2 } },
		if group then text_button(if group.folded then "▸" else "▾", { project_group = "fold", id = id }, SHEPRD) else false,
		ui.row {
			class = "mf-spaces-item",
			align = "center", gap = "small", grow = true, padding = "small",
			cursor = if group then "pointer" else nil,
			msg = if group then { project_group = "open", id = id } else nil,
			to = if group then SHEPRD else nil,
			ui.icon { "folder", size = "small", style = { color = if group then group.color else theme.muted } },
			ui.text {
				if group then group.name else label(labels, "ungrouped", "Ungrouped"),
				weight = "semibold",
				tone = if group then nil else "muted",
				truncate = true,
			},
			ui.spacer(),
			ui.text { tostring(#members), size = "small", tone = "muted" },
		},
		if group then text_button("×", { remove = id }) else false,
	})
	if group and group.folded then return end
	for _, row in members do
		table.insert(rows, ui.row {
			class = "worktree-row",
			align = "center", gap = "small", selected = row.focused,
			style = { padding = { left = 24, right = 8, top = 3, bottom = 3 }, radius = 4 },
			cursor = "pointer",
			carry = if row.linked and mains[row.project_key] then nil else { workspace = row.id },
			msg = { focus_workspace = row.id, endpoint = row.endpoint }, to = SHEPRD,
			context = { menu = "workspace", workspace = row.id, endpoint = row.endpoint },
			ui.icon { if row.linked then "git-branch" else "folder", size = "small", style = { color = theme.muted } },
			ui.text {
				row.label,
				weight = if row.focused then "bold" else nil,
				truncate = true,
				tone = if row.dormant and not row.focused then "muted" else nil,
			},
		})
	end
end

local function view_popover_content(props: {
	grouped: boolean,
	antigravity: boolean,
	has_groups: boolean,
	has_host_grouping: boolean,
	workspace_count: number,
	group_count: number,
	antigravity_count: number,
	host_mode: string,
	theme: any,
	labels: any,
})
	local theme = props.theme or {}
	local labels = props.labels
	local items = {}

	table.insert(items, popover_section_label(label(labels, "sidebar_view", "SIDEBAR VIEW")))
	table.insert(items, popover_option {
		icon = if not props.grouped and not props.antigravity then "check" else nil,
		title = label(labels, "workspaces", "Workspaces"),
		desc = label(labels, "workspaces_desc", "All hosts, repositories & worktrees"),
		badge = if props.workspace_count > 0 then tostring(props.workspace_count) else nil,
		selected = not props.grouped and not props.antigravity,
		msg = { set_view = "workspaces" },
		theme = theme,
	})
	if props.has_groups then
		table.insert(items, popover_option {
			icon = if props.grouped and not props.antigravity then "check" else nil,
			title = label(labels, "project_groups", "Project Groups"),
			desc = label(labels, "project_groups_desc", "Custom folders & multi-repo agents"),
			badge = if props.group_count > 0 then tostring(props.group_count) else nil,
			selected = props.grouped and not props.antigravity,
			msg = { set_view = "groups" },
			theme = theme,
		})
	end
	table.insert(items, popover_option {
		icon = if props.antigravity then "check" else nil,
		title = "Antigravity 会话",
		desc = "按工作区分组，随时恢复已关闭会话",
		badge = if props.antigravity_count > 0 then tostring(props.antigravity_count) else nil,
		selected = props.antigravity,
		msg = { set_view = "antigravity" },
		theme = theme,
	})

	if props.has_host_grouping then
		table.insert(items, ui.row {
			height = 1,
			shrink = false,
			style = { background = theme.active, margin = { x = 6, y = 4 } },
		})
		table.insert(items, popover_section_label(label(labels, "host_grouping", "HOST GROUPING")))
		table.insert(items, popover_option {
			icon = if props.host_mode == "by_host" then "circle-check" else "circle",
			title = label(labels, "by_host", "By host"),
			desc = label(labels, "by_host_desc", "Grouped under each device"),
			selected = not props.grouped and not props.antigravity and props.host_mode == "by_host",
			msg = { pick_host_grouping = "by_host" },
			theme = theme,
		})
		table.insert(items, popover_option {
			icon = if props.host_mode == "merged" then "circle-check" else "circle",
			title = label(labels, "merged", "Merged by project"),
			desc = label(labels, "merged_desc", "Same repo combined across hosts"),
			selected = not props.grouped and not props.antigravity and props.host_mode == "merged",
			msg = { pick_host_grouping = "merged" },
			theme = theme,
		})
		table.insert(items, popover_option {
			icon = if props.host_mode == "hide_host" then "circle-check" else "circle",
			title = label(labels, "hide_host", "Hide host headings"),
			desc = label(labels, "hide_host_desc", "Flat worktrees directly under repos"),
			selected = not props.grouped and not props.antigravity and props.host_mode == "hide_host",
			msg = { pick_host_grouping = "hide_host" },
			theme = theme,
		})
	end

	return ui.column {
		gap = "none",
		style = {
			padding = { x = 5, y = 5 },
			radius = 10,
			background = theme.surface,
			border = "all",
			border_color = theme.active,
		},
		table.unpack(items),
	}
end

return mod {
	init = function(previous)
		return {
			grouped = previous and previous.grouped or false,
			antigravity = previous and previous.antigravity,
			menu_open = false,
		}
	end,
	update = function(state, msg)
		if msg == "toggle" then
			state.grouped = not state.grouped
			state.antigravity = false
			state.menu_open = false
			state.name, state.remove = nil, nil
			return state, { { to = SHEPRD, msg = { set_antigravity_sessions = false } } }
		elseif msg == "toggle_menu" then
			state.menu_open = not state.menu_open
		elseif msg == "close_menu" then
			state.menu_open = false
		elseif msg == "new" then
			state.menu_open = false
			state.name = ""
		elseif msg == "cancel" then
			state.name, state.remove = nil, nil
		elseif type(msg) == "table" and msg.set_view ~= nil then
			local v = msg.set_view
			state.grouped = v == "groups"
			state.antigravity = v == "antigravity"
			state.menu_open = false
			state.name, state.remove = nil, nil
			return state, { { to = SHEPRD, msg = { set_antigravity_sessions = state.antigravity } } }
		elseif type(msg) == "table" and msg.set_grouped ~= nil then
			state.grouped = msg.set_grouped == true
			state.antigravity = false
			state.menu_open = false
			state.name, state.remove = nil, nil
			return state, { { to = SHEPRD, msg = { set_antigravity_sessions = false } } }
		elseif type(msg) == "table" and msg.pick_host_grouping then
			state.grouped = false
			state.antigravity = false
			state.menu_open = false
			state.name, state.remove = nil, nil
			return state, {
				{ to = SHEPRD, msg = { set_antigravity_sessions = false } },
				{ to = SHEPRD, msg = { set_merge_hosts = msg.pick_host_grouping } },
			}
		elseif type(msg) == "table" and msg.edit then
			state.name = msg.value or ""
		elseif type(msg) == "table" and msg.create and state.name then
			local name = state.name
			state.name = nil
			return state, { { to = SHEPRD, msg = { project_group = "create", name = name } } }
		elseif type(msg) == "table" and msg.remove then
			state.remove = msg.remove
		elseif msg == "confirm" and state.remove then
			local id = state.remove
			state.remove = nil
			return state, { { to = SHEPRD, msg = { project_group = "remove", id = id } } }
		elseif type(msg) == "table" and msg.drop and msg.phase == "drop" and msg.carry then
			return state, { { to = SHEPRD, msg = { project_group = "move", workspace = msg.carry.workspace,
				id = if msg.drop == true then nil else msg.drop } } }
		end
	end,
	view = function(state, app)
		local sheprd = app.sheprd or {}
		local theme = app.sheprd_theme or {}
		local labels = sheprd.sidebar_header
		local devices = sheprd.devices or {}
		local device
		for _, item in devices do
			if item.selected and item.project_groups then device = item end
		end
		local height = sheprd.sidebar_title_height or 0
		local has_groups = device ~= nil
		local antigravity_count = sheprd.antigravity_sessions_count or 0
		local antigravity = height > 0 and (if state.antigravity ~= nil then state.antigravity == true else sheprd.antigravity_sessions_active == true)
		local grouped = height > 0 and not antigravity and has_groups and state.grouped == true
		local group_count = if has_groups then #device.project_groups else 0
		local has_host_grouping = sheprd.moonframe_layouts == true and #devices > 1
		local has_menu = true
		local host_mode = if sheprd.hide_host == true then "hide_host"
			elseif sheprd.merge_hosts == true then "merged"
			else "by_host"

		local workspace_count = 0
		for _, row in sheprd.workspaces or {} do
			if not row.group_session then
				workspace_count += 1
			end
		end

		local rows = {}
		if grouped then
			local by_group = { ungrouped = {} }
			local mains = {}
			for _, group in device.project_groups do by_group[group.id] = {} end
			for _, row in sheprd.workspaces or {} do
				if not row.group_session then
					if row.project_key and not row.linked then mains[row.project_key] = true end
					table.insert(by_group[row.project_group or "ungrouped"] or by_group.ungrouped, row)
				end
			end
			if #device.project_groups == 0 and state.name == nil then
				table.insert(rows, ui.row {
					style = { padding = { x = 10, y = 6 } },
					ui.text {
						label(labels, "empty_groups", "No project groups yet. Click + to group repos together."),
						size = "small",
						tone = "muted",
					},
				})
			end
			for _, group in device.project_groups do section(group, by_group[group.id], rows, mains, theme, labels) end
			section(nil, by_group.ungrouped, rows, mains, theme, labels)
		end

		local menu_open = has_menu and state.menu_open == true

		-- Title label with animated slot swap between Workspaces, Project Groups, and Antigravity Sessions.
		local title_slot = ui.row {
			key = if antigravity then "title-antigravity" elseif grouped then "title-groups" else "title-workspaces",
			class = "mf-spaces-slot",
			align = "center",
			gap = "small",
			shrink = false,
			ui.icon {
				if antigravity then "app-sparkles" elseif grouped then "folder" else "app-terminal",
				size = "small",
				style = { color = if antigravity or grouped then theme.accent else theme.subtext },
			},
			ui.text {
				if antigravity then "Antigravity 会话" elseif grouped then label(labels, "project_groups", "Project Groups") else label(labels, "workspaces", "Workspaces"),
				size = "small",
				weight = "bold",
				truncate = true,
			},
			if grouped and group_count > 0 then ui.row {
				shrink = false,
				style = {
					padding = { x = 5, y = 1 },
					radius = 4,
					background = theme.active,
				},
				ui.text { tostring(group_count), size = "small", tone = "muted" },
			} else false,
		}

		local title_control
		if has_menu then
			local trigger = ui.row {
				class = "mf-spaces-trigger",
				height = math.max(height - 8, 22),
				align = "center",
				gap = "small",
				cursor = "pointer",
				msg = "toggle_menu",
				tooltip = label(labels, "switch_tooltip", "Switch sidebar view or host grouping"),
				style = {
					padding = { x = 6, y = 0 },
					radius = 6,
					background = if menu_open then theme.active else nil,
				},
				title_slot,
				ui.icon {
					if menu_open then "chevron-up" else "chevron-down",
					size = "small",
					style = { color = theme.muted },
				},
			}
			title_control = ui.popover {
				class = "mf-spaces-popover-shell",
				open = menu_open,
				dismiss = "close_menu",
				side = "bottom",
				align = "start",
				gap = 4,
				width = 256,
				keys = { escape = "close_menu" },
				content = view_popover_content {
					grouped = grouped,
					antigravity = antigravity,
					has_groups = has_groups,
					has_host_grouping = has_host_grouping,
					workspace_count = workspace_count,
					group_count = group_count,
					antigravity_count = antigravity_count,
					host_mode = host_mode,
					theme = theme,
					labels = labels,
				},
				trigger,
			}
		else
			title_control = ui.row {
				align = "center",
				gap = "small",
				style = { padding = { x = 6, y = 0 } },
				title_slot,
			}
		end

		-- Right-side contextual actions swap smoothly while the sidebar toggle stays pinned.
		local show_sweep = not grouped and not antigravity and (sheprd.merged or 0) > 0
		local show_fold = not grouped and not antigravity and sheprd.hosts_folded ~= nil and not (sheprd.merge_hosts == true)
		local show_pause = not grouped and not antigravity and sheprd.remote_paused ~= nil
		local has_context_actions = grouped or show_sweep or show_fold or show_pause

		local context_actions = if grouped then
			ui.row {
				key = "actions-groups",
				class = "mf-spaces-actions",
				align = "center",
				gap = "none",
				shrink = false,
				icon_btn("plus", label(labels, "new_group", "New project group"), "new", nil, theme.accent),
			}
		elseif has_context_actions then
			ui.row {
				key = "actions-workspaces",
				class = "mf-spaces-actions",
				align = "center",
				gap = "none",
				shrink = false,
				if show_sweep then icon_btn("app-sparkles", label(labels, "remove_merged", "Remove merged worktrees"), { command = "remove_merged_worktrees" }, SHEPRD, theme.muted) else false,
				if show_fold then icon_btn(
					if sheprd.hosts_folded then "app-expand-all" else "app-collapse-all",
					if sheprd.hosts_folded then label(labels, "expand_all_hosts", "Expand all hosts") else label(labels, "collapse_all_hosts", "Collapse all hosts"),
					{ command = "toggle_all_hosts" },
					SHEPRD,
					theme.muted
				) else false,
				if show_pause then icon_btn(
					if sheprd.remote_paused then "app-play" else "app-pause",
					if sheprd.remote_paused then label(labels, "resume_remote_hosts", "Resume all remote hosts") else label(labels, "pause_remote_hosts", "Pause all but local"),
					{ command = "toggle_pause_remote_hosts" },
					SHEPRD,
					if sheprd.remote_paused then theme.subtext else theme.muted
				) else false,
			}
		else false

		local header_row = if height > 0 then ui.row {
			height = height,
			shrink = false,
			align = "center",
			gap = "none",
			style = {
				background = theme.sidebar,
				border = "bottom",
				border_color = theme.active,
				padding = { x = 6, y = 0 },
			},
			ui.row { grow = true, align = "center", title_control },
			context_actions,
			if has_context_actions then ui.row {
				width = 1,
				height = 14,
				shrink = false,
				style = { background = theme.active, margin = { x = 4 } },
			} else false,
			icon_btn("app-panel-left", label(labels, "toggle_sidebar", "Sidebar"), { command = "toggle_sidebar" }, SHEPRD, theme.subtext),
		} else false

		local inline_new = if grouped and state.name ~= nil then ui.row {
			key = "inline-new-group",
			class = "mf-spaces-inline",
			shrink = false,
			style = { padding = { x = 8, y = 6 }, border = "bottom", border_color = theme.active },
			ui.input {
				id = "new-project-group",
				focus = true,
				value = state.name,
				placeholder = label(labels, "group_name_placeholder", "Group name"),
				change = { edit = true },
				submit = { create = true },
				keys = { escape = "cancel" },
			},
		} else false

		local inline_remove = if grouped and state.remove then ui.row {
			key = "inline-remove-group",
			class = "mf-spaces-inline",
			shrink = false,
			align = "center",
			gap = "small",
			style = { padding = { x = 8, y = 6 }, border = "bottom", border_color = theme.active },
			text_button(label(labels, "remove_group", "Remove group"), "confirm"),
			text_button(label(labels, "cancel", "Cancel"), "cancel"),
		} else false

		local body = if antigravity then
			ui.column {
				key = "pane-antigravity",
				class = "mf-spaces-pane",
				grow = true,
				gap = "none",
				ui.view {
					name = "sheprd",
					id = "antigravity_sessions",
					props = { region = "antigravity_sessions" },
				},
			}
		elseif grouped then
			ui.column {
				key = "pane-groups",
				class = "mf-spaces-pane",
				grow = true,
				scroll = true,
				gap = "none",
				style = { padding = { y = 4 } },
				table.unpack(rows),
			}
		else
			ui.column {
				key = "pane-workspaces",
				class = "mf-spaces-pane",
				grow = true,
				gap = "none",
				ui.view {
					name = "sheprd",
					id = "worktrees",
					props = { region = "worktrees", hosted_header = height > 0 },
				},
			}

		return ui.column {
			grow = true,
			gap = "none",
			header_row,
			inline_new,
			inline_remove,
			body,
		}
	end,
}
