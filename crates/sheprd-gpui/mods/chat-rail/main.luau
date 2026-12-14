--!strict
-- The default ACP chat right pane: CI on the default branch, TODO progress, pull requests, sub-agents,
-- background shells, monitors, tasks, and changed files. Copy this folder into
-- <config>/sheprd/gpui-mods/<your-name>/ to customize it in Luau.
local ui = require("@sheprd/ui")

local MAX_ROWS = 24

local function label_or(value, fallback)
	if type(value) == "string" and value ~= "" then
		return value
	end
	return fallback
end

local function section_header(id, key, title, badge_text, badge_tone, subtitle, folded, action)
	local row = ui.row({
		id = id,
		gap = "small",
		align = "center",
		expanded = not folded,
		aria_label = title,
		msg = { toggle_section = key, folded = folded },
		ui.text({ text = title, weight = "bold", tone = "muted", size = "small", truncate = action ~= nil }),
		ui.spacer(),
	})
	if subtitle then
		table.insert(row, ui.text({ text = subtitle, tone = "muted", size = "small", truncate = true }))
	end
	if action then
		table.insert(row, action)
	end
	table.insert(row, ui.badge({ text = badge_text, tone = badge_tone }))
	return row
end

local function status_badge(item, running_word, labels)
	if item.state == "running" then
		return ui.badge({ text = running_word, tone = "accent" })
	elseif item.state == "finished" then
		return ui.badge({ text = label_or(labels.done, "done"), tone = "success" })
	elseif item.state == "failed" then
		return ui.badge({ text = label_or(labels.failed, "failed"), tone = "danger" })
	else
		return ui.badge({ text = label_or(labels.stopped, "stopped"), tone = "muted" })
	end
end

local function running_subtext(item)
	local has_elapsed = item.elapsed ~= "" and item.elapsed ~= "0s"
	local has_detail = item.detail ~= nil and item.detail ~= ""
	if has_elapsed and has_detail then
		return item.elapsed .. " · " .. item.detail
	elseif has_detail then
		return item.detail
	elseif has_elapsed then
		return item.elapsed
	end
	return nil
end

local function activity_row(item, icon_name, running_word, read_only, labels)
	local row = ui.row({
		gap = "small",
		align = "center",
		inspect = item.call_id,
		ui.icon({ name = icon_name, tone = "muted" }),
		ui.text({
			text = item.label,
			tone = if item.state == "running" then "normal" else "muted",
			truncate = true,
		}),
		ui.spacer(),
		status_badge(item, running_word, labels),
	})
	if item.state == "running" and item.stoppable and not read_only then
		table.insert(
			row,
			ui.button({
				id = "chat-rail-stop-" .. item.call_id,
				name = "stop",
				tone = "danger",
				aria_label = label_or(item.stop_label, "Stop " .. item.label),
				stop = item.call_id,
			})
		)
	end
	local sub = if item.state == "running" then running_subtext(item) else nil
	if sub then
		return ui.column({
			gap = "none",
			row,
			ui.text({ text = sub, tone = "muted", size = "small", truncate = true }),
		})
	end
	return row
end

local function plan_section(state, chat)
	local total = #chat.plan
	if total == 0 then
		return nil
	end
	local labels = chat.labels or {}
	local done = 0
	local active_step = nil
	for _, step in chat.plan do
		if step.status == "completed" then
			done += 1
		elseif step.status == "in_progress" and not active_step then
			active_step = step.content
		end
	end

	local folded = state.folded["plan"] == true
	local badge_tone = if done == total then "success" else "muted"
	local section = ui.column({ gap = "small" })
	table.insert(
		section,
		section_header(
			"chat-rail-section-3",
			"plan",
			label_or(labels.plan, "TODO"),
			tostring(done) .. "/" .. tostring(total),
			badge_tone,
			if folded then active_step else nil,
			folded
		)
	)
	table.insert(section, ui.progress({ value = done / total, tone = "success" }))
	if not folded then
		local body = ui.column({ id = "chat-plan", gap = "small" })
		local shown = math.min(total, MAX_ROWS)
		for i = 1, shown do
			local step = chat.plan[i]
			local icon_name = "status-outline-idle"
			local icon_tone = "muted"
			local text_tone = "normal"
			local weight = "normal"
			local strike = false
			if step.status == "completed" then
				icon_name = "status-solid-done"
				icon_tone = "success"
				text_tone = "muted"
				strike = true
			elseif step.status == "in_progress" then
				icon_name = "status-solid-working"
				icon_tone = "warning"
				weight = "bold"
			end
			table.insert(
				body,
				ui.row({
					gap = "small",
					align = "center",
					ui.icon({ name = icon_name, tone = icon_tone }),
					ui.text({
						text = step.content,
						tone = text_tone,
						weight = weight,
						strike = strike,
						truncate = true,
					}),
				})
			)
		end
		if total > MAX_ROWS then
			table.insert(
				body,
				ui.text({
					text = label_or(labels.plan_more, "+" .. tostring(total - MAX_ROWS) .. " more"),
					tone = "muted",
					size = "small",
				})
			)
		end
		table.insert(section, body)
	end
	return section
end

local CI_MARKS = { success = "✓", danger = "✕", accent = "◌", muted = "–" }

-- CI on the default branch, when the chat's checkout has it out: the newest
-- commit's run, its verdict, and each check that failed or still runs.
local function main_ci_section(state, chat)
	local ci = chat.main_ci
	if not ci then
		return nil
	end
	local folded = state.folded["main_ci"] == true
	local section = ui.column({ gap = "small" })
	table.insert(
		section,
		section_header("chat-rail-section-main-ci", "main_ci", ci.title, ci.summary, ci.tone, nil, folded)
	)
	if not folded then
		local body = ui.column({ id = "chat-main-ci", gap = "small" })
		table.insert(
			body,
			ui.row({
				id = "chat-rail-main-ci-commit",
				gap = "small",
				align = "center",
				open_url = ci.url,
				ui.text({ text = CI_MARKS[ci.tone] or "–", tone = ci.tone }),
				ui.text({ text = ci.headline, truncate = true }),
				ui.spacer(),
				ui.text({ text = ci.short_oid, tone = "muted", size = "small" }),
			})
		)
		local total = #ci.checks
		for i = 1, math.min(total, MAX_ROWS) do
			local check = ci.checks[i]
			local row = ui.row({
				id = "chat-rail-main-ci-check-" .. tostring(i - 1),
				gap = "small",
				align = "center",
				ui.text({ text = CI_MARKS[check.tone] or "–", tone = check.tone, size = "small" }),
				ui.text({ text = check.name, truncate = true, size = "small" }),
			})
			if check.url then
				row.open_url = check.url
			end
			table.insert(body, row)
		end
		if total > MAX_ROWS then
			table.insert(
				body,
				ui.text({ text = "+" .. tostring(total - MAX_ROWS) .. " more", tone = "muted", size = "small" })
			)
		end
		table.insert(section, body)
	end
	return section
end

local function pull_requests_section(state, chat)
	local total = #chat.pull_requests
	if total == 0 then
		return nil
	end
	local labels = chat.labels or {}
	local folded = state.folded["pull_requests"] == true
	local section = ui.column({ gap = "small" })
	table.insert(
		section,
		section_header(
			"chat-rail-section-5",
			"pull_requests",
			label_or(labels.pull_requests, "PULL REQUESTS"),
			tostring(total),
			"muted",
			nil,
			folded
		)
	)
	if not folded then
		local body = ui.column({ id = "chat-pull-requests", gap = "small" })
		local shown = math.min(total, MAX_ROWS)
		for i = 1, shown do
			local pr = chat.pull_requests[i]
			local tone = pr.tone or "accent"
			local text_tone = nil
			if pr.mentioned then
				text_tone = "muted"
				if i == 1 or not chat.pull_requests[i - 1].mentioned then
					table.insert(
						body,
						ui.text({ text = label_or(labels.mentioned, "Mentioned"), tone = "muted", size = "small" })
					)
				end
			end
			table.insert(
				body,
				ui.row({
					id = "chat-rail-pull-request-" .. tostring(i - 1),
					gap = "small",
					align = "center",
					open_url = pr.url,
					ui.icon({ name = "pull-request", tone = tone }),
					ui.text({ text = pr.title, truncate = true, tone = text_tone }),
					ui.spacer(),
					ui.badge({ text = "#" .. tostring(pr.number), tone = tone }),
				})
			)
		end
		if total > MAX_ROWS then
			table.insert(
				body,
				ui.text({
					text = label_or(labels.pull_requests_more, "+" .. tostring(total - MAX_ROWS) .. " more"),
					tone = "muted",
					size = "small",
				})
			)
		end
		table.insert(section, body)
	end
	return section
end

local function work_section(
	state,
	chat,
	items,
	key,
	section_id,
	title,
	summary_label,
	ended_label,
	more_label,
	icon_name,
	running_word
)
	if #items == 0 then
		return nil
	end
	local labels = chat.labels or {}
	local running = {}
	local ended = {}
	for _, item in items do
		if item.state == "running" then
			table.insert(running, item)
		else
			table.insert(ended, item)
		end
	end

	local folded = state.folded[key] == true
	local fallback_summary = if #running > 0
		then tostring(#running) .. " running"
		else tostring(#ended) .. " ended"
	local badge_text = label_or(summary_label, fallback_summary)
	local badge_tone = if #running > 0 then "accent" else "muted"
	local section = ui.column({ gap = "small" })
	table.insert(section, section_header(section_id, key, title, badge_text, badge_tone, nil, folded))
	if not folded then
		for _, item in running do
			table.insert(section, activity_row(item, icon_name, running_word, chat.read_only, labels))
		end
		if #ended > 0 then
			local show_ended = state.ended[key] == true
			local fold_text = label_or(ended_label, tostring(#ended) .. " ended")
			table.insert(
				section,
				ui.row({
					gap = "small",
					align = "center",
					expanded = show_ended,
					aria_label = fold_text,
					msg = { toggle_ended = key, shown = show_ended },
					ui.icon({
						name = if show_ended then "chevron-down" else "chevron-right",
						tone = "muted",
					}),
					ui.text({
						text = fold_text,
						tone = "muted",
						size = "small",
					}),
				})
			)
			if show_ended then
				local shown = math.min(#ended, MAX_ROWS)
				for i = 1, shown do
					table.insert(section, activity_row(ended[i], icon_name, running_word, chat.read_only, labels))
				end
				if #ended > MAX_ROWS then
					table.insert(
						section,
						ui.text({
							text = label_or(more_label, "+" .. tostring(#ended - MAX_ROWS) .. " more"),
							tone = "muted",
							size = "small",
						})
					)
				end
			end
		end
	end
	return section
end

-- `prefix` names the row's list; a resolved row is muted and opens its
-- conversation instead of drafting a fix.
local function review_issue_row(index, item, prefix: string?, resolved: boolean?)
	local has_id = not resolved and type(item.id) == "string" and item.id ~= ""
	local has_url = type(item.url) == "string" and item.url ~= ""
	local has_loc = type(item.location) == "string" and item.location ~= ""
	local has_rule = type(item.rule) == "string" and item.rule ~= ""
	local row_id = (prefix or "chat-rail-review-issue") .. "-" .. tostring(index - 1)

	local top_props: { [any]: any } = {
		gap = "small",
		align = "center",
	}
	if not (has_loc or has_rule) then
		top_props.id = row_id
		if has_id then
			top_props.draft_review = item.id
		elseif has_url then
			top_props.open_url = item.url
		end
	end
	local tone = if resolved then "muted" else (item.tone or "muted")
	table.insert(top_props, ui.badge({ text = item.severity or "Info", tone = tone }))
	if item.is_security then
		table.insert(top_props, ui.icon({ name = "shield", tone = if resolved then "muted" else "danger" }))
	end
	table.insert(
		top_props,
		ui.text({ text = item.title, truncate = true, tone = if resolved then "muted" else "normal" })
	)
	-- Which services reported it, when several are in play.
	if type(item.sources) == "table" and #item.sources > 0 then
		local tags = ui.text({ text = table.concat(item.sources, "+"), tone = "muted", size = "small" })
		if type(item.source_names) == "string" and item.source_names ~= "" then
			tags = ui.tooltip({ text = item.source_names, tags })
		end
		table.insert(top_props, tags)
	end
	local top = ui.row(top_props)

	if has_loc or has_rule then
		local meta_props: { [any]: any } = { gap = "small", align = "center" }
		if has_loc then
			table.insert(meta_props, ui.text({ text = item.location, tone = "muted", size = "small", truncate = true }))
		end
		table.insert(meta_props, ui.spacer())
		if has_rule then
			table.insert(meta_props, ui.text({ text = item.rule, tone = "muted", size = "small" }))
		end
		local col_props: { [any]: any } = {
			id = row_id,
			gap = "none",
			top,
			ui.row(meta_props),
		}
		if has_id then
			col_props.draft_review = item.id
		elseif has_url then
			col_props.open_url = item.url
		end
		return ui.column(col_props)
	end
	return top
end

-- The resolved findings, folded under the open ones.
local function review_fold(state, body, key, items, label, fallback, prefix, resolved)
	if type(items) ~= "table" or #items == 0 then
		return
	end
	local shown = state.ended[key] == true
	local text = label_or(label, tostring(#items) .. " " .. fallback)
	table.insert(
		body,
		ui.row({
			id = prefix .. "-fold",
			gap = "small",
			align = "center",
			expanded = shown,
			aria_label = text,
			msg = { toggle_ended = key, shown = shown },
			ui.icon({ name = if shown then "chevron-down" else "chevron-right", tone = "muted" }),
			ui.text({ text = text, tone = "muted", size = "small", truncate = true }),
		})
	)
	if not shown then
		return
	end
	for i = 1, math.min(#items, MAX_ROWS) do
		table.insert(body, review_issue_row(i, items[i], prefix, resolved))
	end
	if #items > MAX_ROWS then
		table.insert(
			body,
			ui.text({ text = "+" .. tostring(#items - MAX_ROWS) .. " more", tone = "muted", size = "small" })
		)
	end
end

local function review_issues_section(state, chat)
	local g = chat.reviews or chat.greptile
	if not g then
		return nil
	end
	local items = g.findings
	if not items or #items == 0 then
		items = {}
		if g.security_findings then
			for _, item in g.security_findings do
				table.insert(items, item)
			end
		end
		if g.review_findings then
			for _, item in g.review_findings do
				table.insert(items, item)
			end
		end
	end
	local total = #items
	local folds = #(g.resolved_findings or {})
	if total == 0 and folds == 0 and g.confidence_score == nil and g.pr_number == nil then
		return nil
	end
	local labels = chat.labels or {}
	local folded = state.folded["greptile"] == true
	local badge_text = label_or(labels.review_open_count, tostring(total) .. " open")
	local badge_tone = "muted"
	for _, item in items do
		if item.severity == "P0" or item.is_security then
			badge_tone = "danger"
			break
		elseif item.severity == "P1" then
			badge_tone = "warning"
		end
	end
	if total == 0 and g.confidence_score ~= nil and not g.incomplete then
		badge_tone = "success"
	end

	local section = ui.column({ gap = "small" })
	table.insert(
		section,
		section_header(
			"chat-rail-section-7",
			"greptile",
			label_or(labels.review_issues, "REVIEW ISSUES"),
			badge_text,
			badge_tone,
			nil,
			folded,
			if total > 0 and not g.incomplete then ui.button({
				id = "chat-rail-review-fix-all",
				label = label_or(labels.review_fix_all, "Fix all"),
				tone = "accent",
				draft_all_reviews = true,
			}) else nil
		)
	)
	if not folded then
		local body = ui.column({ id = "chat-review-issues", gap = "small" })
		local shown = math.min(total, MAX_ROWS)
		for i = 1, shown do
			table.insert(body, review_issue_row(i, items[i]))
		end
		if total > MAX_ROWS then
			table.insert(
				body,
				ui.text({
					text = label_or(labels.review_more, "+" .. tostring(total - MAX_ROWS) .. " more"),
					tone = "muted",
					size = "small",
				})
			)
		end
		review_fold(
			state,
			body,
			"review_resolved",
			g.resolved_findings,
			labels.review_resolved,
			"resolved",
			"chat-rail-review-resolved",
			true
		)
		local footer = labels.review_footer
		if (type(footer) ~= "string" or footer == "") and (g.confidence_score ~= nil or g.pr_number ~= nil) then
			local parts = {}
			if g.confidence_score ~= nil then
				table.insert(parts, "Confidence " .. tostring(g.confidence_score) .. "/5")
			end
			if g.pr_number ~= nil then
				table.insert(parts, "PR #" .. tostring(g.pr_number))
			end
			footer = table.concat(parts, " · ")
		end
		local footer_row: { [any]: any } = {
			gap = "small",
			align = "center",
		}
		if type(footer) == "string" and footer ~= "" then
			table.insert(footer_row, ui.text({ text = footer, tone = "muted", size = "small", truncate = true }))
		end
		table.insert(footer_row, ui.spacer())
		-- Shown while some signed-in service can queue a review.
		if g.pr_number ~= nil and (g.can_review ~= false or g.triggering) then
			local trigger_label = if g.triggering
				then label_or(labels.review_triggering, "Queuing…")
				else label_or(labels.review_trigger, "Review")
			table.insert(
				footer_row,
				ui.button({
					id = "chat-rail-review-trigger",
					label = trigger_label,
					tone = if g.triggering then "muted" else "accent",
					disabled = g.triggering == true,
					trigger_review = true,
				})
			)
		end
		table.insert(
			footer_row,
			ui.button({
				id = "chat-rail-review-refresh",
				label = label_or(labels.review_refresh, "Refresh"),
				tone = "accent",
				refresh_reviews = true,
			})
		)
		table.insert(body, ui.divider())
		table.insert(body, ui.row(footer_row))
		table.insert(section, body)
	end
	return section
end

local function changed_section(state, chat)
	local total = #chat.changed
	if total == 0 then
		return nil
	end
	local labels = chat.labels or {}
	local folded = state.folded["changed"] == true
	local section = ui.column({ gap = "small" })
	table.insert(
		section,
		section_header(
			"chat-rail-section-4",
			"changed",
			label_or(labels.changed, "CHANGED"),
			tostring(total),
			"muted",
			nil,
			folded
		)
	)
	if not folded then
		local body = ui.column({ id = "chat-changed", gap = "small" })
		local shown = math.min(total, MAX_ROWS)
		for i = 1, shown do
			local file = chat.changed[i]
			local row = ui.row({
				gap = "small",
				align = "center",
				ui.icon({ name = "file", tone = "muted" }),
				ui.text({ text = file.short_path, truncate = true }),
				ui.spacer(),
			})
			if file.added ~= nil then
				table.insert(row, ui.badge({ text = "+" .. tostring(file.added), tone = "success" }))
			end
			if file.removed ~= nil then
				table.insert(row, ui.badge({ text = "−" .. tostring(file.removed), tone = "danger" }))
			end
			table.insert(body, row)
		end
		if total > MAX_ROWS then
			table.insert(
				body,
				ui.text({
					text = label_or(labels.changed_more, "+" .. tostring(total - MAX_ROWS) .. " more"),
					tone = "muted",
					size = "small",
				})
			)
		end
		table.insert(section, body)
	end
	return section
end

return sheprd.mod({
	watch = { "chat" },

	init = function()
		return {
			folded = {},
			ended = {},
		}
	end,

	update = function(state, msg)
		if type(msg) == "table" then
			if type(msg.toggle_section) == "string" then
				local key = msg.toggle_section
				local current = if type(msg.folded) == "boolean"
					then msg.folded
					else (state.folded[key] == true)
				state.folded[key] = not current
			elseif type(msg.toggle_ended) == "string" then
				local key = msg.toggle_ended
				local current = if type(msg.shown) == "boolean"
					then msg.shown
					else (state.ended[key] == true)
				state.ended[key] = not current
			end
		end
		return state
	end,

	view = function(state, app)
		local chat = app.chat
		if not chat then
			return nil
		end
		local labels = chat.labels or {}

		local sections = {}
		local function add(section)
			if section then
				table.insert(sections, section)
			end
		end

		add(main_ci_section(state, chat))
		add(pull_requests_section(state, chat))
		add(review_issues_section(state, chat))
		add(plan_section(state, chat))
		add(
			work_section(
				state,
				chat,
				chat.subagents,
				"subagents",
				"chat-rail-section-0",
				label_or(labels.subagents, "SUB AGENTS"),
				labels.subagents_summary,
				labels.subagents_ended,
				labels.subagents_more,
				"chevron-right",
				label_or(labels.working, "working")
			)
		)
		add(
			work_section(
				state,
				chat,
				chat.shells,
				"shells",
				"chat-rail-section-1",
				label_or(labels.shells, "SHELLS"),
				labels.shells_summary,
				labels.shells_ended,
				labels.shells_more,
				"terminal",
				label_or(labels.running, "running")
			)
		)
		add(
			work_section(
				state,
				chat,
				chat.monitors,
				"monitors",
				"chat-rail-section-2",
				label_or(labels.monitors, "MONITORS"),
				labels.monitors_summary,
				labels.monitors_ended,
				labels.monitors_more,
				"pulse",
				label_or(labels.watching, "watching")
			)
		)
		add(
			work_section(
				state,
				chat,
				chat.tasks,
				"tasks",
				"chat-rail-section-6",
				label_or(labels.tasks, "TASKS"),
				labels.tasks_summary,
				labels.tasks_ended,
				labels.tasks_more,
				"sparkles",
				label_or(labels.running, "running")
			)
		)
		add(changed_section(state, chat))

		if #sections == 0 then
			return nil
		end

		local root = ui.column({ gap = "large" })
		for i, section in sections do
			if i > 1 then
				table.insert(root, ui.divider())
			end
			table.insert(root, section)
		end
		return root
	end,
})
