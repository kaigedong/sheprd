chat-credit-per-prompt = { $amount }/提示
chat-credit-chat = 本对话 { $amount }
chat-credit-hour = 最近一小时 { $amount }
chat-credit-pace = { $window ->
    [weekly] 每周额度的 { $rate } 速率
    [monthly] 每月额度的 { $rate } 速率
    [daily] 每日额度的 { $rate } 速率
   *[session] 5小时额度的 { $rate } 速率
}
chat-credit-pace-out = { $window ->
    [weekly] 每周额度的 { $rate } 速率（{ $runs_out }后用完）
    [monthly] 每月额度的 { $rate } 速率（{ $runs_out }后用完）
    [daily] 每日额度的 { $rate } 速率（{ $runs_out }后用完）
   *[session] 5小时额度的 { $rate } 速率（{ $runs_out }后用完）
}
chat-credit-pace-spent = { $window ->
    [weekly] 每周额度已用完（{ $resets_in }后重置）
    [monthly] 每月额度已用完（{ $resets_in }后重置）
    [daily] 每日额度已用完（{ $resets_in }后重置）
   *[session] 5小时额度已用完（{ $resets_in }后重置）
}
chat-credit-hint-prompt = 使用 { $model } 每个提示约 { $amount }
chat-credit-hint-chat = 本对话已用 { $amount }（按 API 价格为 { $dollars }）
chat-credit-hint-hour = 最近一小时已用 { $amount }
chat-credit-hint-pace = { $window ->
    [weekly] 正以每周额度的 { $rate } 速率消耗，可维持到 { $resets_in } 后重置。
    [monthly] 正以每月额度的 { $rate } 速率消耗，可维持到 { $resets_in } 后重置。
    [daily] 正以每日额度的 { $rate } 速率消耗，可维持到 { $resets_in } 后重置。
   *[session] 正以 5 小时额度的 { $rate } 速率消耗，可维持到 { $resets_in } 后重置。
}
chat-credit-hint-pace-out = { $window ->
    [weekly] 正以每周额度的 { $rate } 速率消耗，按此速度将在 { $runs_out } 后用完（{ $resets_in } 后重置）。
    [monthly] 正以每月额度的 { $rate } 速率消耗，按此速度将在 { $runs_out } 后用完（{ $resets_in } 后重置）。
    [daily] 正以每日额度的 { $rate } 速率消耗，按此速度将在 { $runs_out } 后用完（{ $resets_in } 后重置）。
   *[session] 正以 5 小时额度的 { $rate } 速率消耗，按此速度将在 { $runs_out } 后用完（{ $resets_in } 后重置）。
}
chat-credit-hint-pace-spent = { $window ->
    [weekly] 每周额度已用完，将在 { $resets_in } 后重置。
    [monthly] 每月额度已用完，将在 { $resets_in } 后重置。
    [daily] 每日额度已用完，将在 { $resets_in } 后重置。
   *[session] 5 小时额度已用完，将在 { $resets_in } 后重置。
}
chat-credit-hint-measured = 已根据套餐 5 小时窗口的 { $spans } 个区间测得。
chat-credit-hint-partly = 套餐平均值已在 { $spans } 个区间中测得；此模型和思考级别仍为估算。
chat-credit-hint-estimated = 在读取足够多次套餐用量之前，按 API 价格估算。
chat-credit-suggest-light = 轻量任务：{ $model } 应该足够，额度为 { $factor }。
chat-credit-suggest-deep = 深度工作：{ $model } 可能更好，额度为 { $factor }。
chat-credit-suggest-use = 使用 { $model }
