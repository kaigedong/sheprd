# Plan credit along the composer's foot. $amount is a share of the plan's
# five-hour window, such as 0.8%, or while the plan is not yet measured an
# API price, such as $0.42.
chat-credit-per-prompt = { $amount }/prompt
chat-credit-chat = { $amount } this chat
chat-credit-hour = { $amount } last hour
# Plan credit pace against the plan's budget window ($window: weekly, monthly,
# daily, or session). $rate is a multiplier such as 1.5×; $runs_out and
# $resets_in are countdowns such as 1d 4h and 3d 12h.
chat-credit-pace = { $window ->
    [weekly] using { $rate } weekly credit
    [monthly] using { $rate } monthly credit
    [daily] using { $rate } daily credit
   *[session] using { $rate } 5h credit
}
chat-credit-pace-out = { $window ->
    [weekly] using { $rate } weekly credit (out in { $runs_out })
    [monthly] using { $rate } monthly credit (out in { $runs_out })
    [daily] using { $rate } daily credit (out in { $runs_out })
   *[session] using { $rate } 5h credit (out in { $runs_out })
}
chat-credit-pace-spent = { $window ->
    [weekly] weekly credit spent (resets in { $resets_in })
    [monthly] monthly credit spent (resets in { $resets_in })
    [daily] daily credit spent (resets in { $resets_in })
   *[session] 5h credit spent (resets in { $resets_in })
}
# The line's tooltip, one sentence per line. $model is a model's id, such
# as claude-opus-5-5; $dollars is an API price; $spans counts the stretches
# between two plan reads that measured it.
chat-credit-hint-prompt = About { $amount } per prompt with { $model }
chat-credit-hint-chat = This chat used { $amount } ({ $dollars } at API prices)
chat-credit-hint-hour = The last hour used { $amount }
chat-credit-hint-pace = { $window ->
    [weekly] Using { $rate } your weekly credit pace; lasts until reset in { $resets_in }.
    [monthly] Using { $rate } your monthly credit pace; lasts until reset in { $resets_in }.
    [daily] Using { $rate } your daily credit pace; lasts until reset in { $resets_in }.
   *[session] Using { $rate } your 5-hour credit pace; lasts until reset in { $resets_in }.
}
chat-credit-hint-pace-out = { $window ->
    [weekly] Using { $rate } your weekly credit pace; runs out in { $runs_out } (resets in { $resets_in }).
    [monthly] Using { $rate } your monthly credit pace; runs out in { $runs_out } (resets in { $resets_in }).
    [daily] Using { $rate } your daily credit pace; runs out in { $runs_out } (resets in { $resets_in }).
   *[session] Using { $rate } your 5-hour credit pace; runs out in { $runs_out } (resets in { $resets_in }).
}
chat-credit-hint-pace-spent = { $window ->
    [weekly] Weekly credit is spent; resets in { $resets_in }.
    [monthly] Monthly credit is spent; resets in { $resets_in }.
    [daily] Daily credit is spent; resets in { $resets_in }.
   *[session] 5-hour credit is spent; resets in { $resets_in }.
}
chat-credit-hint-measured = Measured from your plan's 5-hour window over { $spans } stretches between reads.
chat-credit-hint-partly = Your plan's average is measured over { $spans } stretches; this model and thinking level are still estimated.
chat-credit-hint-estimated = Estimated from API prices until Sheprd has read your plan's usage enough times.
# Above the composer: a model suggested for the draft. $model is the
# model's name, such as Sonnet; $factor how much credit it uses against
# the current one, such as 0.3× or ~2.1× while estimated.
chat-credit-suggest-light = Light task: { $model } would likely do, at { $factor } the credit.
chat-credit-suggest-deep = Deep work: { $model } may do better, at { $factor } the credit.
chat-credit-suggest-use = Use { $model }
