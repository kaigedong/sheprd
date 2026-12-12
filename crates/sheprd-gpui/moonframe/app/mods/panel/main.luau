-- Use the same right-hand panel as the classic window: each Sheprd mod's
-- section placed there (`places = ["panel"]` in its mod.toml), and the
-- changed files while they are shown.
return mod {
	init = function(previous)
		return previous or {}
	end,

	update = function() end,

	view = function()
		return ui.view { name = "sheprd", id = "panel", props = { region = "panel" } }
	end,
}
