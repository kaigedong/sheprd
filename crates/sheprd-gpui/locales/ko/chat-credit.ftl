chat-credit-per-prompt = { $amount }/프롬프트
chat-credit-chat = 이 채팅 { $amount }
chat-credit-hour = 최근 1시간 { $amount }
chat-credit-pace = { $window ->
    [weekly] 주간 크레딧의 { $rate } 속도
    [monthly] 월간 크레딧의 { $rate } 속도
    [daily] 일간 크레딧의 { $rate } 속도
   *[session] 5시간 크레딧의 { $rate } 속도
}
chat-credit-pace-out = { $window ->
    [weekly] 주간 크레딧의 { $rate } 속도 ({ $runs_out } 후 소진)
    [monthly] 월간 크레딧의 { $rate } 속도 ({ $runs_out } 후 소진)
    [daily] 일간 크레딧의 { $rate } 속도 ({ $runs_out } 후 소진)
   *[session] 5시간 크레딧의 { $rate } 속도 ({ $runs_out } 후 소진)
}
chat-credit-pace-spent = { $window ->
    [weekly] 주간 크레딧 소진 ({ $resets_in } 후 초기화)
    [monthly] 월간 크레딧 소진 ({ $resets_in } 후 초기화)
    [daily] 일간 크레딧 소진 ({ $resets_in } 후 초기화)
   *[session] 5시간 크레딧 소진 ({ $resets_in } 후 초기화)
}
chat-credit-hint-prompt = { $model }(으)로 프롬프트당 약 { $amount }
chat-credit-hint-chat = 이 채팅 사용량: { $amount } (API 가격으로 { $dollars })
chat-credit-hint-hour = 최근 1시간 사용량: { $amount }
chat-credit-hint-pace = { $window ->
    [weekly] 주간 크레딧의 { $rate } 속도로 사용 중이며 { $resets_in } 후 초기화까지 유지됩니다.
    [monthly] 월간 크레딧의 { $rate } 속도로 사용 중이며 { $resets_in } 후 초기화까지 유지됩니다.
    [daily] 일간 크레딧의 { $rate } 속도로 사용 중이며 { $resets_in } 후 초기화까지 유지됩니다.
   *[session] 5시간 크레딧의 { $rate } 속도로 사용 중이며 { $resets_in } 후 초기화까지 유지됩니다.
}
chat-credit-hint-pace-out = { $window ->
    [weekly] 주간 크레딧의 { $rate } 속도로 사용 중이며 이 속도라면 { $runs_out } 후 소진됩니다 ({ $resets_in } 후 초기화).
    [monthly] 월간 크레딧의 { $rate } 속도로 사용 중이며 이 속도라면 { $runs_out } 후 소진됩니다 ({ $resets_in } 후 초기화).
    [daily] 일간 크레딧의 { $rate } 속도로 사용 중이며 이 속도라면 { $runs_out } 후 소진됩니다 ({ $resets_in } 후 초기화).
   *[session] 5시간 크레딧의 { $rate } 속도로 사용 중이며 이 속도라면 { $runs_out } 후 소진됩니다 ({ $resets_in } 후 초기화).
}
chat-credit-hint-pace-spent = { $window ->
    [weekly] 주간 크레딧이 모두 소진되었습니다 ({ $resets_in } 후 초기화).
    [monthly] 월간 크레딧이 모두 소진되었습니다 ({ $resets_in } 후 초기화).
    [daily] 일간 크레딧이 모두 소진되었습니다 ({ $resets_in } 후 초기화).
   *[session] 5시간 크레딧이 모두 소진되었습니다 ({ $resets_in } 후 초기화).
}
chat-credit-hint-measured = 플랜의 5시간 한도를 { $spans }개 구간에 걸쳐 측정했습니다.
chat-credit-hint-partly = 플랜 평균은 { $spans }개 구간에서 측정했으며, 이 모델과 사고 수준은 아직 추정치입니다.
chat-credit-hint-estimated = 플랜 사용량을 충분히 읽기 전까지는 API 가격으로 추정합니다.
chat-credit-suggest-light = 가벼운 작업: { $model }(으)로 충분할 것 같습니다 (크레딧 { $factor }).
chat-credit-suggest-deep = 깊은 작업: { $model }이(가) 더 나을 수 있습니다 (크레딧 { $factor }).
chat-credit-suggest-use = { $model } 사용
