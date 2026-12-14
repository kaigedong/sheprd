chat-credit-per-prompt = { $amount }/プロンプト
chat-credit-chat = このチャット { $amount }
chat-credit-hour = 直近1時間 { $amount }
chat-credit-pace = { $window ->
    [weekly] 週間クレジットの { $rate } ペース
    [monthly] 月間クレジットの { $rate } ペース
    [daily] 1日クレジットの { $rate } ペース
   *[session] 5時間クレジットの { $rate } ペース
}
chat-credit-pace-out = { $window ->
    [weekly] 週間クレジットの { $rate } ペース（残り { $runs_out }）
    [monthly] 月間クレジットの { $rate } ペース（残り { $runs_out }）
    [daily] 1日クレジットの { $rate } ペース（残り { $runs_out }）
   *[session] 5時間クレジットの { $rate } ペース（残り { $runs_out }）
}
chat-credit-pace-spent = { $window ->
    [weekly] 週間クレジット到達（{ $resets_in }後にリセット）
    [monthly] 月間クレジット到達（{ $resets_in }後にリセット）
    [daily] 1日クレジット到達（{ $resets_in }後にリセット）
   *[session] 5時間クレジット到達（{ $resets_in }後にリセット）
}
chat-credit-hint-prompt = { $model } で1プロンプトあたり約 { $amount }
chat-credit-hint-chat = このチャットの使用量: { $amount }（API 価格で { $dollars }）
chat-credit-hint-hour = 直近1時間の使用量: { $amount }
chat-credit-hint-pace = { $window ->
    [weekly] 週間クレジットの { $rate } ペースで使用中。{ $resets_in }後のリセットまで持ちます。
    [monthly] 月間クレジットの { $rate } ペースで使用中。{ $resets_in }後のリセットまで持ちます。
    [daily] 1日クレジットの { $rate } ペースで使用中。{ $resets_in }後のリセットまで持ちます。
   *[session] 5時間クレジットの { $rate } ペースで使用中。{ $resets_in }後のリセットまで持ちます。
}
chat-credit-hint-pace-out = { $window ->
    [weekly] 週間クレジットの { $rate } ペースで使用中。このペースでは { $runs_out } で上限に達します（{ $resets_in }後にリセット）。
    [monthly] 月間クレジットの { $rate } ペースで使用中。このペースでは { $runs_out } で上限に達します（{ $resets_in }後にリセット）。
    [daily] 1日クレジットの { $rate } ペースで使用中。このペースでは { $runs_out } で上限に達します（{ $resets_in }後にリセット）。
   *[session] 5時間クレジットの { $rate } ペースで使用中。このペースでは { $runs_out } で上限に達します（{ $resets_in }後にリセット）。
}
chat-credit-hint-pace-spent = { $window ->
    [weekly] 週間クレジットの上限に達しました（{ $resets_in }後にリセット）。
    [monthly] 月間クレジットの上限に達しました（{ $resets_in }後にリセット）。
    [daily] 1日クレジットの上限に達しました（{ $resets_in }後にリセット）。
   *[session] 5時間クレジットの上限に達しました（{ $resets_in }後にリセット）。
}
chat-credit-hint-measured = プランの5時間枠を { $spans } 区間にわたって測定しました。
chat-credit-hint-partly = プランの平均は { $spans } 区間で測定済みです。このモデルと思考レベルはまだ推定です。
chat-credit-hint-estimated = プランの使用量を十分に読み取るまでは、API 価格からの推定です。
chat-credit-suggest-light = 軽い作業: { $model } で十分そうです（クレジット { $factor }）。
chat-credit-suggest-deep = 深い作業: { $model } の方が良いかもしれません（クレジット { $factor }）。
chat-credit-suggest-use = { $model } を使う
