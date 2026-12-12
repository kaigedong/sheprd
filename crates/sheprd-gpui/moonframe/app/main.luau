-- The window's layout. Everything here is yours to move, and each part is a
-- mod in mods/: copy one to ~/.config/sheprd/mods to change it.
-- Built on Moonframe's `split-tree` so every non-classic layout supports live
-- resizing, full-canvas command centers, Cmd-drag pane swap/re-split, and
-- one-click saving to ~/.config/sheprd/layouts/*.json.

local LAYOUTS_PROVIDER = "provider:sheprd_layouts"
local TREE_SCOPE = "sheprd-window"
local layout_switcher = use "sheprd-layout-switcher"
local split_tree = use "split-tree"

local function region(name: string)
	return ui.view { name = "sheprd", id = name, props = { region = name } }
end

local AGENTS_LEAST = 60
local WORKTREES_LEAST = 120

local LAYOUTS = {
	{ id = "classic",        name = "Classic",          origin = "Sheprd default · Stacked worktrees over agents",          icon = "panel-left" },
	{ id = "three_pane",     name = "Three-Pane",       origin = "⌘-draggable worktrees, agents & body side-by-side",        icon = "columns-2" },
	{ id = "settled_stream", name = "Settled Stream",   origin = "Inspired by T3 Code & iOS Agent View · Active + Settled",  icon = "layers" },
	{ id = "project_dock",   name = "Project Dock",     origin = "Inspired by Conductor & Finder Columns (⌘-draggable)",     icon = "folder" },
	{ id = "host_dock",      name = "Host Dock",        origin = "Per-machine rail & deck · always separated by host",       icon = "panel-left" },
	{ id = "host_matrix",    name = "Host Matrix",      origin = "Full-canvas columns per host · unmerged machine view",     icon = "columns-2" },
	{ id = "pipeline",       name = "Factory Pipeline", origin = "Full-canvas Kanban · Needs You → Working → Review",        icon = "rows-2" },
	{ id = "war_room",       name = "War Room",         origin = "Full-canvas multi-worktree mosaic (click to inspect)",     icon = "layout-grid" },
	{ id = "fleet_table",    name = "Fleet Table",      origin = "Full-canvas Linear ops grid (click row to open pane)",     icon = "list" },
	{ id = "chrono_river",   name = "Chrono-River",     origin = "Full-canvas temporal swimlanes & wait walls",              icon = "activity" },
	{ id = "spaces_peek",    name = "Spaces & Peek",    origin = "Inspired by Arc · 4 Essential tiles + Project Spaces",     icon = "sparkles" },
	{ id = "issue_ledger",   name = "Issue Ledger",     origin = "Inspired by Linear & GitHub · Issues & PRs first",         icon = "circle-check" },
	{ id = "agent_arena",    name = "Agent Arena",      origin = "Full-canvas Best-of-N contender comparison arena",         icon = "git-branch" },
	{ id = "swarm_radar",    name = "Swarm Radar",      origin = "Full-canvas urgency gravity command center",               icon = "circle" },
}

local OVERVIEW_LAYOUTS = {
	host_matrix  = { mod = "host_matrix" },
	war_room     = { mod = "war_room" },
	swarm_radar  = { mod = "swarm_radar" },
	pipeline     = { mod = "pipeline" },
	fleet_table  = { mod = "fleet_table" },
	chrono_river = { mod = "chrono_river" },
	agent_arena  = { mod = "agent_arena" },
}

local LAYOUT_MODS = {
	"settled_agents", "project_dock", "host_dock", "host_matrix", "pipeline",
	"war_room", "fleet_table", "chrono_river", "spaces_peek", "issue_ledger",
	"agent_arena", "swarm_radar",
}

local PANE_TITLES = {
	body = "Active Workspace",
	worktrees_col = "Worktrees",
	classic_stack = "Classic Sidebar",
	settled_agents = "Settled Stream",
	project_dock = "Project Dock",
	host_dock = "Host Dock",
	host_matrix = "Host Matrix",
	war_room = "War Room",
	pipeline = "Factory Pipeline",
	fleet_table = "Fleet Table",
	chrono_river = "Chrono-River",
	spaces_peek = "Spaces & Peek",
	issue_ledger = "Issue Ledger",
	agent_arena = "Agent Arena",
	swarm_radar = "Swarm Radar",
	details = "Details",
	worktrees = "Worktrees",
	agents = "Agents",
}

local DEFAULT_PANE_SIZES = {
	worktrees_col = 220,
	settled_agents = 300,
	classic_stack = 280,
	project_dock = 440,
	host_dock = 460,
	host_matrix = 460,
	spaces_peek = 340,
	issue_ledger = 350,
	war_room = 460,
	swarm_radar = 440,
	pipeline = 260,
	fleet_table = 260,
	chrono_river = 250,
	agent_arena = 220,
	details = 300,
	worktrees = 240,
	agents = 260,
}

local function leaf(id: string, size: number?)
	return { id = id, kind = "leaf", title = PANE_TITLES[id] or id, size = size }
end

local function sized_leaf(id: string)
	if id == "body" then return leaf(id, nil) end
	return leaf(id, DEFAULT_PANE_SIZES[id])
end

local function split_node(id: string, kind: string, a: any, b: any)
	return { id = id, kind = kind, a = a, b = b }
end

local function slot_node(mod_name: string, prefix: string, size: number?)
	if mod_name == "three_pane" then
		return split_node(`{prefix}-3p`, "row", leaf("worktrees_col", 240), leaf("settled_agents", 280))
	end
	return leaf(mod_name, size)
end

local function default_tree_for(layout_id: string, meta: any)
	if meta and meta.custom then
		if type(meta.tree) == "table" then return meta.tree end
		local slug = meta.slug or "x"
		local node: any = leaf("body")
		if meta.right and meta.right.mod then
			node = split_node(`c-right-{slug}`, "row", node, slot_node(meta.right.mod, `c-r-{slug}`, meta.right.width or 300))
		end
		if meta.top and meta.top.mod then
			node = split_node(`c-top-{slug}`, "column", slot_node(meta.top.mod, `c-t-{slug}`, meta.top.height or 240), node)
		end
		if meta.bottom and meta.bottom.mod then
			node = split_node(`c-bot-{slug}`, "column", node, slot_node(meta.bottom.mod, `c-b-{slug}`, meta.bottom.height or 180))
		end
		if meta.left and meta.left.mod then
			node = split_node(`c-left-{slug}`, "row", slot_node(meta.left.mod, `c-l-{slug}`, meta.left.width or 344), node)
		end
		return node
	end
	if layout_id == "three_pane" then
		return split_node("s-3p-out", "row", leaf("worktrees_col", 220), split_node("s-3p-in", "row", leaf("settled_agents", 260), leaf("body")))
	elseif layout_id == "project_dock" then
		return split_node("s-dock", "row", leaf("project_dock", 464), leaf("body"))
	elseif layout_id == "host_dock" then
		return split_node("s-hdock", "row", leaf("host_dock", 464), leaf("body"))
	elseif layout_id == "host_matrix" then
		return split_node("s-hmat", "column", leaf("host_matrix", 280), leaf("body"))
	elseif layout_id == "spaces_peek" then
		return split_node("s-spaces", "row", leaf("spaces_peek", 344), leaf("body"))
	elseif layout_id == "issue_ledger" then
		return split_node("s-issues", "row", leaf("issue_ledger", 360), leaf("body"))
	elseif layout_id == "war_room" then
		return split_node("s-war", "row", leaf("war_room", 480), leaf("body"))
	elseif layout_id == "swarm_radar" then
		return split_node("s-radar", "row", leaf("swarm_radar", 440), leaf("body"))
	elseif layout_id == "pipeline" then
		return split_node("s-pipe", "column", leaf("pipeline", 260), leaf("body"))
	elseif layout_id == "fleet_table" then
		return split_node("s-fleet", "column", leaf("fleet_table", 260), leaf("body"))
	elseif layout_id == "chrono_river" then
		return split_node("s-chrono", "column", leaf("chrono_river", 250), leaf("body"))
	elseif layout_id == "agent_arena" then
		return split_node("s-arena", "column", leaf("agent_arena", 220), leaf("body"))
	end
	return split_node("s-settled", "row", leaf("settled_agents", 344), leaf("body"))
end

-- Binary split-tree helpers for live Cmd-drag swap & re-split (modeled on Moonframe PR #362)
local function zone_at(x: number, y: number): string
	local left_d, right_d, top_d, bot_d = x, 1 - x, y, 1 - y
	local best = math.min(left_d, right_d, top_d, bot_d)
	if best >= 0.25 then return "center" end
	if best == left_d then return "left"
	elseif best == right_d then return "right"
	elseif best == top_d then return "top"
	end
	return "bottom"
end

local function is_leaf(n: any): boolean
	return type(n) == "table" and n.kind ~= "row" and n.kind ~= "column"
end

local function collect_leaves(node: any, out: { string })
	if type(node) ~= "table" then return end
	if is_leaf(node) then
		table.insert(out, node.id)
	else
		collect_leaves(node.a, out)
		collect_leaves(node.b, out)
	end
end

local function tree_key(node: any): string
	if type(node) ~= "table" then return "" end
	if is_leaf(node) then return node.id end
	return `{node.kind}({tree_key(node.a)},{tree_key(node.b)})`
end

local function swap_leaves(node: any, a_id: string, b_id: string): any
	if type(node) ~= "table" then return node end
	if is_leaf(node) then
		if node.id == a_id then return sized_leaf(b_id)
		elseif node.id == b_id then return sized_leaf(a_id)
		end
		return node
	end
	return split_node(node.id, node.kind, swap_leaves(node.a, a_id, b_id), swap_leaves(node.b, a_id, b_id))
end

local function remove_leaf(node: any, target_id: string): any
	if type(node) ~= "table" then return nil end
	if is_leaf(node) then
		return if node.id == target_id then nil else node
	end
	local a = remove_leaf(node.a, target_id)
	local b = remove_leaf(node.b, target_id)
	if not a then return b end
	if not b then return a end
	return split_node(node.id, node.kind, a, b)
end

local function insert_split(node: any, target_id: string, new_leaf: any, zone: string, new_id: string): any
	if type(node) ~= "table" then return node end
	if is_leaf(node) then
		if node.id ~= target_id then return node end
		local kind = if zone == "left" or zone == "right" then "row" else "column"
		if zone == "left" or zone == "top" then
			return split_node(new_id, kind, new_leaf, node)
		end
		return split_node(new_id, kind, node, new_leaf)
	end
	return split_node(
		node.id,
		node.kind,
		insert_split(node.a, target_id, new_leaf, zone, new_id),
		insert_split(node.b, target_id, new_leaf, zone, new_id)
	)
end

local function move_pane_tree(root: any, src_id: string, dst_id: string, zone: string, seq: number): any
	if not root or src_id == dst_id then return nil end
	if zone == "center" then
		return swap_leaves(root, src_id, dst_id)
	end
	local without = remove_leaf(root, src_id)
	if not without then return nil end
	local moved = insert_split(without, dst_id, sized_leaf(src_id), zone, `s-move-{seq}`)
	if tree_key(moved) == tree_key(root) then return nil end
	return moved
end

local function two_leaf_area(zone: string)
	if zone == "left" then return { left = 0, top = 0, width = 0.5, height = 1 }
	elseif zone == "right" then return { left = 0.5, top = 0, width = 0.5, height = 1 }
	elseif zone == "top" then return { left = 0, top = 0, width = 1, height = 0.5 }
	elseif zone == "bottom" then return { left = 0, top = 0.5, width = 1, height = 0.5 }
	end
	return nil
end

local function active_mods_for(layout_id: string, extra: { string }?, overview_open: boolean?)
	local need: { [string]: boolean } = {}
	if extra and #extra > 0 then
		for _, m in ipairs(extra) do
			need[m] = true
			if m == "three_pane" then need.settled_agents = true end
		end
	elseif layout_id == "settled_stream" or layout_id == "three_pane" then
		need.settled_agents = true
	elseif OVERVIEW_LAYOUTS[layout_id] then
		need[OVERVIEW_LAYOUTS[layout_id].mod] = true
	elseif layout_id == "project_dock" or layout_id == "host_dock" or layout_id == "spaces_peek" or layout_id == "issue_ledger" then
		need[layout_id] = true
	elseif string.sub(layout_id, 1, 7) == "custom:" then
		for _, m in ipairs(LAYOUT_MODS) do need[m] = true end
	end
	local single_pane = OVERVIEW_LAYOUTS[layout_id] ~= nil and overview_open ~= true
	local is_three_pane = layout_id == "three_pane" or need.three_pane == true or (need.worktrees_col == true and need.settled_agents == true)
	local fx = {
		{ to = "move_cue", msg = { single_pane = single_pane } },
		{ to = "settled_agents", msg = { three_pane = is_three_pane } },
		{ to = "provider:sheprd", msg = { three_pane = is_three_pane } },
	}
	for _, m in ipairs(LAYOUT_MODS) do
		table.insert(fx, { to = m, msg = { active = need[m] == true } })
	end
	return fx
end

local function sync_layout_id(state, msg): string
	if type(msg.layout_id) == "string" and msg.layout_id ~= "" then
		state.window_layout = msg.layout_id
	end
	if msg.created_seq then
		state.acked_created_seq = msg.created_seq
	end
	return state.window_layout or "settled_stream"
end

local function activate_layout(state, new_id: string)
	state.window_layout = new_id
	state.overview_body_open = false
	state.drop = nil
	local leaves = {}
	if state.trees and state.trees[new_id] then
		collect_leaves(state.trees[new_id], leaves)
	end
	return state, active_mods_for(new_id, if #leaves > 0 then leaves else nil, false)
end

local function slugify(name: string): string
	local cleaned = string.gsub(string.lower(name), "[^a-z0-9]+", "-")
	cleaned = string.gsub(cleaned, "^%-+", "")
	cleaned = string.gsub(cleaned, "%-+$", "")
	return if cleaned == "" then "custom-layout" else string.sub(cleaned, 1, 40)
end

local function all_layouts(app)
	local out = {}
	for _, item in ipairs(LAYOUTS) do table.insert(out, item) end
	local custom_data = app and app.sheprd_layouts
	if custom_data and type(custom_data.layouts) == "table" then
		for _, item in ipairs(custom_data.layouts) do table.insert(out, item) end
	end
	return out
end

local function layout_meta(id: string, app)
	for _, item in ipairs(all_layouts(app)) do
		if item.id == id then return item end
	end
	return LAYOUTS[1]
end

local function default_enabled()
	local map = {}
	for _, item in ipairs(LAYOUTS) do map[item.id] = true end
	return map
end

local function is_layout_enabled(state, item): boolean
	local explicit = state.enabled_layouts[item.id]
	if explicit ~= nil then return explicit == true end
	return item.custom == true
end

local function enabled_list(state, app)
	local out = {}
	for _, item in ipairs(all_layouts(app)) do
		if is_layout_enabled(state, item) then table.insert(out, item) end
	end
	if #out == 0 then table.insert(out, LAYOUTS[1]) end
	return out
end

local function effective_layout_id(state, app): string
	local custom_data = app and app.sheprd_layouts
	if custom_data and (custom_data.created_seq or 0) > (state.acked_created_seq or 0) and custom_data.last_created then
		for _, item in ipairs(all_layouts(app)) do
			if item.id == custom_data.last_created then return item.id end
		end
	end
	local candidate = state.window_layout or "settled_stream"
	for _, item in ipairs(all_layouts(app)) do
		if item.id == candidate then return candidate end
	end
	return "settled_stream"
end

local function lists_height(state: any): number
	return math.max(state.height - (state.menu_bar or 0) - (state.build or 0) - state.header - state.sidebar_title - state.devices - 6, 0)
end

local function agents_height(state: any): number
	local room = lists_height(state)
	local height = state.agents or room / 2
	return math.max(AGENTS_LEAST, math.min(height, room - WORKTREES_LEAST))
end

local function handle(look: string?, axis: string)
	return ui.row {
		class = if axis == "y" then "sheprd-grip sheprd-grip-y" else "sheprd-grip sheprd-grip-x",
		state = look or "idle",
		shrink = false,
	}
end

local function edge_look(look: string?, phase: string): string?
	if phase == "hover" then return if look == "held" or look == "dragged" then look else "near"
	elseif phase == "down" then return "held"
	elseif phase == "move" then return if look then "dragged" else nil
	end
	return nil
end

local function classic_sidebar(state, sheprd, theme)
	return ui.column {
		class = "sheprd-left",
		grow = true,
		gap = "none",
		style = { background = theme.sidebar },
		ui.column { grow = true, gap = "none", ui.mount "worktrees" },
		ui.mount "actions",
		if sheprd.agents_list ~= false then ui.column {
			class = "sheprd-lower",
			shrink = false,
			gap = "none",
			ui.row {
				class = "sheprd-agents-edge",
				height = 6, shrink = false, align = "center", justify = "center",
				style = { border = "top", border_color = theme.active },
				cursor = "row-resize",
				tooltip = "Drag to resize, double-click to reset",
				pointer = { agents_edge = true },
				hover = true,
				handle(state.agents_edge, "x"),
			},
			ui.column {
				class = "sheprd-agents-pane",
				height = agents_height(state), shrink = false, gap = "none",
				ui.mount "agents",
			},
		} else false,
		if state.devices > 0 then ui.row { height = state.devices, shrink = false, gap = "none", ui.mount "devices" } else false,
	}
end

local function worktrees_col(state, theme)
	return ui.column {
		grow = true,
		gap = "none",
		style = { background = theme.sidebar },
		ui.column { grow = true, gap = "none", ui.mount "worktrees" },
		ui.mount "actions",
		if state.devices > 0 then ui.row { height = state.devices, shrink = false, gap = "none", ui.mount "devices" } else false,
	}
end

return mod {
	window = { size = { width = 1200, height = 780 }, titlebar = "hidden", traffic_lights = { x = 9, y = 9 } },

	init = function(previous)
		return {
			acked_created_seq = 0,
			activity_bar = 48,
			agents = previous and previous.agents,
			devices = 0,
			draft_activity_bar = true,
			draft_bottom = "none",
			draft_desc = "",
			draft_error = nil,
			draft_icon = "sparkles",
			draft_left = "settled_agents",
			draft_name = "",
			draft_right = "none",
			draft_scaffold_mod = false,
			draft_status_bar = true,
			draft_top = "none",
			draft_use_tree = false,
			drop = nil,
			enabled_layouts = previous and previous.enabled_layouts or default_enabled(),
			header = 34,
			header_right = 0,
			header_top = 0,
			height = 780,
			layout_create = false,
			layout_customize = false,
			layout_menu = false,
			left = 300,
			menu_bar = 0,
			mods_synced = false,
			move_seq = 1,
			overview_body_open = previous and previous.overview_body_open or false,
			panel = 0,
			sidebar_title = 32,
			status_bar = 24,
			titlebar = 0,
			trees = previous and previous.trees or {},
			window_layout = previous and previous.window_layout or "settled_stream",
		}
	end,

	update = function(state, msg)
		if type(msg) ~= "table" then return end
		if msg.left then
			state.activity_bar = msg.activity_bar
			state.build = msg.build
			state.devices = msg.devices or 0
			state.header = msg.header
			state.header_right = msg.header_right or 0
			state.header_top = msg.header_top or 0
			state.full_header = msg.full_header
			state.height = msg.height or state.height
			state.left = msg.left
			state.menu_bar = msg.menu_bar or 0
			state.panel = msg.panel or 0
			state.sidebar_region = msg.sidebar_region
			state.zen = msg.zen
			state.sidebar_title = msg.sidebar_title or 0
			state.status_bar = msg.status_bar
			state.titlebar = msg.titlebar or 0
			if not state.mods_synced then
				state.mods_synced = true
				local lid = state.window_layout or "settled_stream"
				local leaves = {}
				if state.trees and state.trees[lid] then collect_leaves(state.trees[lid], leaves) end
				return state, active_mods_for(lid, if #leaves > 0 then leaves else nil, state.overview_body_open)
			end
		elseif msg.action == "pane_drop" then
			if msg.other_window then return end
			local carried = msg.carry
			local src_id = type(carried) == "table" and carried.scope == TREE_SCOPE and type(carried.pane) == "string" and carried.pane or nil
			local target_id = type(msg.target) == "string" and msg.target or nil
			local lid = sync_layout_id(state, msg)
			local cur_root = (state.trees and state.trees[lid]) or msg.root or default_tree_for(lid, nil)
			if msg.phase == "leave" then
				if state.drop and state.drop.target == target_id then state.drop = nil end
			elseif msg.phase == "over" then
				if not src_id or not target_id or src_id == target_id then
					state.drop = nil
					return
				end
				local x = if type(msg.x) == "number" then msg.x else 0.5
				local y = if type(msg.y) == "number" then msg.y else 0.5
				local zone = zone_at(x, y)
				local preview = move_pane_tree(cur_root, src_id, target_id, zone, state.move_seq)
				if not preview then
					zone = "center"
				end
				local two_leaf = cur_root and is_leaf(cur_root.a) and is_leaf(cur_root.b)
				local area = if two_leaf and zone ~= "center" then two_leaf_area(zone) else nil
				state.drop = { source = src_id, target = target_id, zone = zone, area = area }
			elseif msg.phase == "drop" then
				state.drop = nil
				if not src_id or not target_id or src_id == target_id then return end
				local x = if type(msg.x) == "number" then msg.x else 0.5
				local y = if type(msg.y) == "number" then msg.y else 0.5
				local zone = zone_at(x, y)
				local next_tree = move_pane_tree(cur_root, src_id, target_id, zone, state.move_seq)
					or move_pane_tree(cur_root, src_id, target_id, "center", state.move_seq)
				if next_tree then
					state.move_seq += 1
					state.trees = state.trees or {}
					state.trees[lid] = next_tree
					state.overview_body_open = true
				end
			end
		elseif msg.action == "carry_end" then
			state.drop = nil
		elseif msg.reset_layout_tree then
			local lid = sync_layout_id(state, msg)
			if state.trees then state.trees[lid] = nil end
			state.drop = nil
		elseif msg.open_save_arrangement then
			sync_layout_id(state, msg)
			state.layout_menu = true
			state.layout_create = true
			state.layout_customize = false
			state.draft_use_tree = true
			state.draft_tree = msg.root
			state.draft_error = nil
		elseif msg.show_overview_body ~= nil then
			local lid = sync_layout_id(state, msg)
			state.overview_body_open = msg.show_overview_body == true
			local single = OVERVIEW_LAYOUTS[lid] ~= nil and not state.overview_body_open
			return state, { { to = "move_cue", msg = { single_pane = single } } }
		elseif msg.toggle_overview_body then
			local lid = sync_layout_id(state, msg)
			state.overview_body_open = not state.overview_body_open
			local single = OVERVIEW_LAYOUTS[lid] ~= nil and not state.overview_body_open
			return state, { { to = "move_cue", msg = { single_pane = single } } }
		elseif msg.toggle_layout_menu then
			state.layout_menu = not state.layout_menu
			if not state.layout_menu then
				state.layout_customize = false
				state.layout_create = false
				state.draft_tree = nil
				state.draft_error = nil
			end
		elseif msg.close_layout_menu then
			state.layout_menu = false
			state.layout_customize = false
			state.layout_create = false
			state.draft_tree = nil
			state.draft_error = nil
		elseif msg.toggle_layout_customize then
			state.layout_customize = not state.layout_customize
			state.layout_create = false
		elseif msg.open_new_layout then
			local lid = sync_layout_id(state, msg)
			state.layout_create = true
			state.layout_customize = false
			state.draft_use_tree = (state.trees and state.trees[lid] ~= nil) or false
			state.draft_tree = msg.root
			state.draft_error = nil
		elseif msg.cancel_new_layout then
			state.layout_create = false
			state.draft_tree = nil
			state.draft_error = nil
		elseif msg.set_draft_name ~= nil then
			state.draft_name = msg.value or ""
			state.draft_error = nil
		elseif msg.set_draft_desc ~= nil then
			state.draft_desc = msg.value or ""
		elseif msg.set_draft_icon then
			state.draft_icon = msg.set_draft_icon
		elseif msg.set_draft_left then
			state.draft_left = msg.set_draft_left
		elseif msg.set_draft_top then
			state.draft_top = msg.set_draft_top
		elseif msg.set_draft_right then
			state.draft_right = msg.set_draft_right
		elseif msg.toggle_draft_use_tree then
			state.draft_use_tree = not state.draft_use_tree
		elseif msg.toggle_draft_activity then
			state.draft_activity_bar = not state.draft_activity_bar
		elseif msg.toggle_draft_status then
			state.draft_status_bar = not state.draft_status_bar
		elseif msg.toggle_draft_scaffold then
			state.draft_scaffold_mod = not state.draft_scaffold_mod
		elseif msg.submit_new_layout then
			local trimmed = string.match(state.draft_name or "", "^%s*(.-)%s*$") or ""
			if trimmed == "" then
				state.draft_error = "Please enter a name for your layout"
				return
			end
			local slug = slugify(trimmed)
			local lid = state.window_layout or "settled_stream"
			local create_payload: any = {
				name = trimmed,
				description = state.draft_desc or "",
				icon = state.draft_icon or "sparkles",
				show_activity_bar = state.draft_activity_bar ~= false,
				show_status_bar = state.draft_status_bar ~= false,
				scaffold_mod = state.draft_scaffold_mod == true,
			}
			local needed = {}
			if state.draft_use_tree then
				local tree = (state.trees and state.trees[lid]) or state.draft_tree or default_tree_for(lid, nil)
				create_payload.tree = tree
				collect_leaves(tree, needed)
			else
				local left_width = if state.draft_left == "three_pane" then 520
					elseif state.draft_left == "project_dock" or state.draft_left == "host_dock" or state.draft_left == "war_room" or state.draft_left == "host_matrix" then 464
					else 344
				create_payload.left_mod = state.draft_left or "none"
				create_payload.left_width = left_width
				create_payload.top_mod = state.draft_top or "none"
				create_payload.top_height = if state.draft_top == "agent_arena" then 176 else 240
				create_payload.right_mod = state.draft_right or "none"
				create_payload.right_width = 300
				create_payload.bottom_mod = state.draft_bottom or "none"
				create_payload.bottom_height = 180
				needed = { state.draft_left, state.draft_top, state.draft_right, state.draft_bottom }
			end
			state.window_layout = `custom:{slug}`
			state.enabled_layouts[`custom:{slug}`] = true
			state.draft_name = ""
			state.draft_desc = ""
			state.draft_error = nil
			state.draft_scaffold_mod = false
			state.draft_use_tree = false
			state.draft_tree = nil
			state.layout_create = false
			state.layout_menu = false
			local fx = { { to = LAYOUTS_PROVIDER, msg = { create = create_payload } } }
			for _, e in ipairs(active_mods_for(`custom:{slug}`, needed)) do table.insert(fx, e) end
			return state, fx
		elseif msg.delete_custom_layout then
			local slug = msg.delete_custom_layout
			local id = msg.id or `custom:{slug}`
			if msg.created_seq then state.acked_created_seq = msg.created_seq end
			state.enabled_layouts[id] = nil
			if state.trees then state.trees[id] = nil end
			local fx = { { to = LAYOUTS_PROVIDER, msg = { delete = slug } } }
			if state.window_layout == id or msg.active_id == id then
				local _, act_fx = activate_layout(state, "settled_stream")
				for _, e in ipairs(act_fx) do table.insert(fx, e) end
			end
			return state, fx
		elseif msg.set_window_layout then
			if msg.created_seq then state.acked_created_seq = msg.created_seq end
			state.layout_menu = false
			state.layout_customize = false
			state.layout_create = false
			return activate_layout(state, msg.set_window_layout)
		elseif msg.cycle_window_layout then
			local list = enabled_list(state, nil)
			local idx = 1
			for i, item in ipairs(list) do
				if item.id == state.window_layout then idx = i break end
			end
			return activate_layout(state, list[(idx % #list) + 1].id)
		elseif msg.toggle_enabled_layout then
			local id = msg.toggle_enabled_layout
			if msg.created_seq then state.acked_created_seq = msg.created_seq end
			local currently_on = if state.enabled_layouts[id] ~= nil then state.enabled_layouts[id] == true else string.sub(id, 1, 7) == "custom:"
			local count = 0
			for _, v in pairs(state.enabled_layouts) do if v then count += 1 end end
			if currently_on and count <= 1 then return end
			state.enabled_layouts[id] = not currently_on
			if not state.enabled_layouts[state.window_layout] then
				return activate_layout(state, enabled_list(state, nil)[1].id)
			end
		elseif msg.preset_layouts == "all" then
			if msg.created_seq then state.acked_created_seq = msg.created_seq end
			state.enabled_layouts = default_enabled()
		elseif msg.preset_layouts == "top3" then
			if msg.created_seq then state.acked_created_seq = msg.created_seq end
			state.enabled_layouts = { classic = true, three_pane = true, settled_stream = true }
			if not state.enabled_layouts[state.window_layout] then
				return activate_layout(state, "settled_stream")
			end
		elseif msg.sidebar_width then
			state.left_edge = edge_look(state.left_edge, msg.phase)
			if msg.phase == "hover" or msg.phase == "leave" then return end
			return state, { { to = "provider:sheprd", msg = msg } }
		elseif msg.agents_edge then
			state.agents_edge = edge_look(state.agents_edge, msg.phase)
			if msg.phase == "down" then
				if msg.clicks == 2 then
					state.agents = nil
					state.dragging = nil
				else
					state.dragging = agents_height(state)
				end
			elseif msg.phase == "move" and state.dragging then
				state.agents = state.dragging - msg.dy
				state.agents = agents_height(state)
			elseif msg.phase == "up" then
				state.dragging = nil
			end
		end
	end,

	view = function(state, app)
		local theme = app.sheprd_theme or {}
		local sheprd = app.sheprd or {}
		local layouts_enabled = sheprd.moonframe_layouts == true
		local layout_id = if layouts_enabled then effective_layout_id(state, app) else "classic"
		local meta = layout_meta(layout_id, app)
		local is_custom = layouts_enabled and meta.custom == true
		local overview = if layouts_enabled and not is_custom then OVERVIEW_LAYOUTS[layout_id] else nil
		local overview_split_open = overview ~= nil and state.overview_body_open == true
		local details = not state.zen and sheprd.moonframe_tools == true and sheprd.details_visible == true
		local lists = not sheprd.section and not state.sidebar_region and sheprd.sidebar_visible ~= false
		local rearranged = layouts_enabled and state.trees ~= nil and state.trees[layout_id] ~= nil
		local current_root = if layout_id == "classic"
			then split_node("s-classic", "row", leaf("classic_stack"), leaf("body"))
			else (state.trees and state.trees[layout_id]) or default_tree_for(layout_id, meta)

		-- Top-right layout switcher NEVER moves across any layout: always pinned at right = 12.
		local switcher_right = 12
		local switcher_items = if state.layout_customize then all_layouts(app) else enabled_list(state, app)
		local switcher_btn = if layouts_enabled and not state.zen then layout_switcher {
			state = state,
			theme = theme,
			meta = meta,
			active_id = layout_id,
			items = switcher_items,
			custom_data = app and app.sheprd_layouts,
			overview = overview ~= nil,
			overview_split_open = overview_split_open,
			rearranged = rearranged,
			current_root = current_root,
			right = switcher_right,
			header_height = state.header,
			merge_hosts = sheprd.merge_hosts ~= false,
		} else false

		local terminals = ui.column {
			grow = true,
			gap = "none",
			region "body",
			if sheprd.moonframe_tools and sheprd.chat_turns then ui.row {
				float = { top = sheprd.chat_turns.top, left = sheprd.chat_turns.left },
				width = sheprd.chat_turns.width,
				height = sheprd.chat_turns.height,
				gap = "none",
				ui.mount "turns",
			} else false,
			if not state.full_header and not state.zen then ui.row {
				float = { top = state.header_top, right = state.header_right },
				width = math.max(state.titlebar, 1),
				height = state.header,
				gap = "none",
				region "titlebar",
			} else false,
		}

		-- Sheprd's right-hand panel beside the terminals: each Sheprd mod's
		-- section placed there (`places = ["panel"]`) and the changed files,
		-- as the status bar holds mods' items. Sheprd sizes it (`state.panel`,
		-- zero while closed), slides it and resizes it from its left edge. It
		-- is always mounted, so Sheprd knows the layout draws it and leaves it
		-- out of the body; without it the body draws its own and the title
		-- bar's end keeps clear of it by `header_right`.
		local body_core = ui.row {
			grow = true,
			gap = "none",
			terminals,
			ui.column { width = state.panel, shrink = false, gap = "none", ui.mount "panel" },
		}

		local body_with_details = if details then ui.hsplit {
			-- A split of its own for each side, so moving Details
			-- left or right does not hand it the terminals' width.
			id = if sheprd.details_left then "body-left" else "body-right",
			divider = false,
			if sheprd.details_left then ui.pane { size = 300, min = 200, fixed = true, ui.mount "details" } else false,
			ui.pane { min = 240, body_core },
			if not sheprd.details_left then ui.pane { size = 300, min = 200, fixed = true, ui.mount "details" } else false,
		} else body_core

		local show_activity = if is_custom then (meta.show_activity_bar ~= false) else true
		local show_status = if is_custom then (meta.show_status_bar ~= false) else true
		local act_w = if show_activity then state.activity_bar else 0

		local status_row = if show_status then ui.row {
			height = state.status_bar, shrink = false, gap = "none",
			style = { background = theme.surface },
			ui.column { grow = true, gap = "none", ui.mount "status" },
		} else false

		local workspace_row
		if layout_id == "classic" or state.zen then
			local left_w = state.left
			local left_content = if state.sidebar_region and not sheprd.section then region "sidebar"
				elseif not lists then false
				else classic_sidebar(state, sheprd, theme)
			local sidebar_header = if not layouts_enabled and not state.full_header and not state.zen then ui.row {
				height = state.header, shrink = false, gap = "none",
				style = { background = theme.sidebar },
				ui.column { grow = true, gap = "none", ui.mount "header" },
			} else false
			local classic_row = ui.row {
				grow = true,
				gap = "none",
				if left_w > 0 and not state.zen then ui.column {
					width = if lists then left_w - 1 else left_w,
					shrink = false,
					gap = "none",
					sidebar_header,
					ui.row {
						grow = true,
						gap = "none",
						if act_w > 0 then ui.column {
							width = act_w, shrink = false, gap = "none",
							style = { background = theme.sidebar },
							ui.mount "activity",
						} else false,
						left_content,
					},
				} else false,
				if not state.zen and state.left > state.activity_bar and (lists or sheprd.sidebar_visible == false) then ui.column {
					style = { background = theme.active },
					width = if lists then 1 else 0,
					shrink = false,
					if not layouts_enabled and not state.full_header then ui.row { height = state.header, style = { background = theme.sidebar } } else false,
					ui.row {
						class = "sheprd-left-edge",
						float = { top = 0, bottom = 0, left = 0, right = -6 },
						align = "center", justify = "center",
						cursor = "ew-resize",
						tooltip = "Drag to resize, double-click to reset",
						pointer = { sidebar_width = true },
						hover = true,
						handle(state.left_edge, "y"),
					},
				} else false,
				ui.column { grow = true, gap = "none", body_with_details, status_row },
			}
			workspace_row = if layouts_enabled then ui.column {
				grow = true,
				gap = "none",
				if not state.full_header and not state.zen then ui.row {
					height = state.header, shrink = false, gap = "none",
					style = { background = theme.sidebar, border = "bottom", border_color = theme.active },
					ui.column { grow = true, gap = "none", ui.mount "header" },
				} else false,
				classic_row,
			} else classic_row
		else
			-- All modern & custom layouts run on Moonframe 1.10's `split-tree`:
			-- resizable splits, Cmd-drag pane swap & re-split, and Full-Canvas zoom!
			-- Respect host sidebar collapse (`sidebar_visible == false`), activity
			-- sections (`sheprd.section`), and compact/nested `region "sidebar"`.
			local root = current_root
			local created_seq = (app and app.sheprd_layouts and app.sheprd_layouts.created_seq) or 0
			local host_sidebar_region = state.sidebar_region == true
				and not sheprd.section
				and not overview
				and sheprd.sidebar_visible ~= false
			local sidebar_collapsed = sheprd.section == true or (not overview and sheprd.sidebar_visible == false)
			local zoomed = if sidebar_collapsed then "body"
				elseif overview and not overview_split_open then overview.mod
				else nil
			local can_rearrange = zoomed == nil and not host_sidebar_region and not is_leaf(root)
			local cmd_held = app and app.modifiers and app.modifiers.secondary == true
			local drop_label = nil
			if state.drop and state.drop.zone then
				local target_title = PANE_TITLES[state.drop.target] or state.drop.target or "Pane"
				if state.drop.zone == "center" then
					drop_label = `⇄ Swap with {target_title}`
				elseif state.drop.zone == "left" then
					drop_label = `◧ Split Left of {target_title}`
				elseif state.drop.zone == "right" then
					drop_label = `◨ Split Right of {target_title}`
				elseif state.drop.zone == "top" then
					drop_label = `⬒ Split Above {target_title}`
				elseif state.drop.zone == "bottom" then
					drop_label = `⬓ Split Below {target_title}`
				end
			end

			local function render_leaf(node)
				local id = node.id
				if id == "body" then return body_with_details
				elseif id == "worktrees_col" then return worktrees_col(state, theme)
				elseif id == "classic_stack" then return classic_sidebar(state, sheprd, theme)
				elseif id == "three_pane" then
					return ui.hsplit {
						id = "leaf-3p",
						ui.pane { size = 220, min = 140, worktrees_col(state, theme) },
						ui.pane { size = 260, min = 160, ui.mount "settled_agents" },
					}
				end
				return ui.mount(id)
			end

			local tree_view = if host_sidebar_region then
				ui.row {
					grow = true,
					gap = "none",
					if state.left > act_w then ui.column {
						width = math.max(state.left - act_w, 0),
						shrink = false,
						gap = "none",
						region "sidebar",
					} else false,
					ui.column { grow = true, gap = "none", body_with_details },
				}
			else
				split_tree {
					root = root,
					render = render_leaf,
					labels = PANE_TITLES,
					zoomed = zoomed,
					min_width = 180,
					min_height = 120,
					carry_on = if can_rearrange then "secondary" else false,
					carry_end = { action = "carry_end" },
					accept = { action = "pane_drop", layout_id = layout_id, created_seq = created_seq, root = root },
					scope = TREE_SCOPE,
					movable = can_rearrange and cmd_held,
					drop_target = state.drop and state.drop.target,
					drop_zone = state.drop and state.drop.zone,
					drop_area = state.drop and state.drop.area,
					drop_label = drop_label,
				}

			local zoomed_non_body = zoomed ~= nil and zoomed ~= "body"
			workspace_row = ui.column {
				grow = true,
				gap = "none",
				if not state.full_header then ui.row {
					height = state.header, shrink = false, gap = "none",
					style = { background = theme.sidebar, border = "bottom", border_color = theme.active },
					ui.column { grow = true, gap = "none", ui.mount "header" },
				} else false,
				ui.row {
					grow = true,
					gap = "none",
					if act_w > 0 then ui.column {
						width = act_w, shrink = false, gap = "none",
						style = { background = theme.sidebar, border = "right", border_color = theme.active },
						ui.mount "activity",
					} else false,
					ui.column {
						grow = true,
						gap = "none",
						style = if zoomed_non_body then { background = theme.background } else nil,
						tree_view,
						status_row,
					},
				},
			}
		end

		return ui.column {
			grow = true,
			gap = "none",
			ui.row { height = state.menu_bar, shrink = false, gap = "none", region "menu_bar" },
			if layouts_enabled then ui.row { width = 0, height = 0, shrink = false, region "host" } else false,
			if state.full_header then ui.row { height = state.header, shrink = false, region "full_header" } else false,
			workspace_row,
			switcher_btn,
			if layouts_enabled and not state.zen then ui.mount "move_cue" else false,
			if not state.zen then ui.mount "build" else false,
			-- The new worktree dialog, over the whole window while open.
			ui.mount "new_worktree",
		}
	end,
}
