# 활동 막대의 자동화 섹션: 호스트마다 herdr-automate가 실행하는 스크립트, 실행 기록, 승인과 설치 대화상자입니다.
# $host는 호스트 이름이고, $name은 작성자가 쓴 스크립트 이름입니다.
automations-title = 자동화
automations-mode-hosts = 호스트
automations-mode-timeline = 타임라인
automations-mode-samples = 예제
automations-updating = 업데이트하는 중…
automations-refresh = 새로 고침
# $used와 $cap은 340k, 1.2M 같은 짧은 수입니다.
automations-meter = 오늘 토큰 { $used } / { $cap }
automations-this-computer = 이 컴퓨터
automations-this-computer-name = 이 컴퓨터
automations-no-hosts = 연결된 호스트가 없습니다.
automations-reading = 읽는 중…
automations-missing-here = 여기에는 sheprd-automate가 설치되어 있지 않고, 이 앱에도 들어 있지 않습니다.
automations-missing-host = 이 호스트에 sheprd-automate가 설치되어 있지 않습니다.
automations-no-scripts = 아직 스크립트가 없습니다. 저장소의 .herdr/automations/에 넣고 `sheprd-automate check`로 확인한 뒤 여기에서 승인하세요.
automations-browse-samples = 예제 둘러보기
automations-samples-intro = Sheprd 자동화로 할 수 있는 일을 보여 주는 바로 쓸 수 있는 스크립트입니다. 예제를 추가하면 개인 스크립트가 되며, 검토하고 승인하면 실행 대상으로 고른 모든 저장소에서 실행됩니다.
automations-samples-no-repo = 아직 자동화가 실행될 저장소가 없습니다. 예제를 추가하기 전에 위의 실행 대상에서 저장소를 고르세요.
automations-repos-runs-on = 실행 대상
automations-repos-none = 저장소 없음
automations-repos-more = { $names } 외 { $more }개
automations-repos-hint = 자동화는 체크한 저장소에서만 실행됩니다. 그 저장소의 스크립트를 불러오고, 개인 스크립트와 예제도 그 저장소들을 대상으로 실행됩니다.
automations-repos-empty = 연결된 호스트에 열려 있거나 알려진 Git 저장소가 없습니다.
automations-sample-add = 추가
automations-sample-added = 추가됨
automations-sample-show-script = 스크립트 보기
automations-sample-hide-script = 스크립트 숨기기
automations-doing-install-sample = 예제를 추가하는 중…
automations-sample-pr-gate-name = PR 관문
automations-sample-pr-gate-category = 풀 리퀘스트
automations-sample-pr-gate-schedule = 30분마다, 또는 채팅에서
automations-sample-pr-gate-description = 에이전트가 열려 있는 모든 열린 풀 리퀘스트를 살핍니다. 채팅의 + 메뉴에서 자동화를 시작하면 그 채팅의 풀 리퀘스트만 살핍니다. 병합 충돌을 확인하고, CI와 Greptile 리뷰가 끝나기를 기다린 뒤, 실패한 내용을 그 PR의 에이전트에게 프롬프트로 보냅니다. 모두 통과한 풀 리퀘스트에는 에이전트 턴을 쓰지 않습니다.
automations-sample-approve-and-merge-name = 승인하고 병합
automations-sample-approve-and-merge-category = 풀 리퀘스트
automations-sample-approve-and-merge-schedule = 채팅에서
automations-sample-approve-and-merge-description = 채팅의 + 메뉴에서 자동화를 실행하면 그 채팅의 풀 리퀘스트를 지금 상태로 승인합니다. CI, Greptile, 병합 충돌을 직접 지켜보고, 네트워크 문제로 실패한 작업을 다시 실행하고, Greptile에 리뷰를 요청하고, 처리된 대화를 해결한 뒤, 같은 커밋에서 모두 통과하면 병합합니다. 고칠 것이 있을 때만 실패 로그와 지적 사항을 담아 그 PR의 에이전트에게 프롬프트를 보냅니다. 사람의 리뷰가 열려 있거나, 다른 사람이 푸시했거나, 에이전트에게 사용자가 필요하면 멈추고 알려 줍니다.
automations-sample-review-spaces-name = 고른 워크스페이스 리뷰
automations-sample-review-spaces-category = 리뷰
automations-sample-review-spaces-schedule = 사이드바에서
automations-sample-review-spaces-description = Sheprd 사이드바에서 워크스페이스를 고르고(범위는 Shift, 하나씩 더하거나 빼기는 Command) 마우스 오른쪽 버튼으로 클릭해 실행합니다. 각 워크스페이스에 새 탭이 열리고, Claude 채팅이 그 브랜치의 작업을 리뷰합니다. 아무것도 고르지 않고 시작하면 저장소의 열린 워크스페이스를 모두 리뷰합니다.
automations-sample-pr-greptile-five-name = PR Greptile 5/5
automations-sample-pr-greptile-five-category = 풀 리퀘스트
automations-sample-pr-greptile-five-schedule = 15분마다
automations-sample-pr-greptile-five-description = 에이전트 탭이 열려 있는 열린 풀 리퀘스트를 모두 확인합니다. Greptile 리뷰 점수가 5/5보다 낮으면 그 에이전트에게 프롬프트를 보냅니다. 에이전트는 5/5에 도달하도록 고치고, 모든 대화를 해결하고, Greptile을 다시 실행하기를 5/5가 될 때까지 반복합니다.
automations-sample-pr-fix-ci-name = PR CI 실패 고치기
automations-sample-pr-fix-ci-category = 풀 리퀘스트
automations-sample-pr-fix-ci-schedule = PR의 CI가 실패할 때
automations-sample-pr-fix-ci-description = GitHub가 CI 실패를 알리면 그 풀 리퀘스트에 열려 있는 에이전트에게 바로 프롬프트를 보냅니다. 커밋의 검사가 모두 끝나고 하나라도 실패했으면 실패한 검사 이름을 보냅니다. 에이전트는 로그를 살피고, 실패를 고치고, push합니다. 커밋마다 한 번만 보내며, 작업 중인 에이전트는 현재 턴이 끝난 뒤 프롬프트를 받습니다.
automations-sample-triage-issues-name = 이슈를 분류해 PR 만들기
automations-sample-triage-issues-category = 이슈
automations-sample-triage-issues-schedule = 평일 09:00
automations-sample-triage-issues-description = 저장소의 열린 이슈를 가져와 중요도(우선순위 라벨, 반응, 활동)로 순위를 매기고, 이미 작업 중인 이슈는 건너뜁니다. 상위 이슈마다 새 워크스페이스와 워크트리에 네이티브 에이전트 채팅을 만들어 수정 계획을 세우게 합니다. 그다음 구현, 커밋, push를 거쳐 PR을 엽니다.
automations-sample-spare-quota-issues-name = 남는 Claude 한도로 이슈 처리
automations-sample-spare-quota-issues-category = 이슈
automations-sample-spare-quota-issues-schedule = 2시간마다
automations-sample-spare-quota-issues-description = 2시간마다 이 호스트의 Claude 요금제 사용량을 읽습니다. 지금까지의 사용 속도로 주간 한도가 초기화될 때 20% 이상 남고 5시간 세션 한도도 바닥나지 않을 것 같으면, 아무도 시작하지 않은 가장 중요한 열린 이슈를 고릅니다. 그다음 새 워크스페이스에 네이티브 Claude 채팅을 열어 이슈를 고치고 풀 리퀘스트를 엽니다.
automations-sample-nightly-ci-name = 야간 main CI 수리
automations-sample-nightly-ci-category = 검증
automations-sample-nightly-ci-schedule = 월–금 03:00
automations-sample-nightly-ci-description = 평일 밤마다 main을 fast-forward하고 저장소의 검증 명령을 실행합니다. 검증이 실패하면 새 워크트리에서 실패 출력의 끝부분을 담아 에이전트 채팅을 시작합니다.
automations-sample-security-check-name = 워크트리 발견 사항을 남기는 보안 점검
automations-sample-security-check-category = 보안
automations-sample-security-check-schedule = 스페이스나 채팅에서
automations-sample-security-check-description = 고른 스페이스에서 실행합니다(워크트리의 어느 채팅에서든 실행할 수도 있습니다). 브랜치의 보안 문제를 점검하는 Claude 채팅 탭을 열고, 그동안 워크트리의 ACP 오른쪽 패인에 진행 막대를 표시합니다. 발견 사항은 공유 워크트리 레일 패널에 게시합니다.
automations-sample-local-review-name = 커밋마다 로컬 리뷰
automations-sample-local-review-category = 리뷰
automations-sample-local-review-schedule = 커밋할 때마다
automations-sample-local-review-description = 저장소의 열린 스페이스를 모두 지켜봅니다. 커밋 뒤 90초 동안 변화가 없으면, 읽기 전용 리뷰 채팅(스페이스마다 하나를 모든 커밋에 다시 쓰며, 명령을 실행하거나 파일을 편집할 수 없음)이 지난 리뷰 이후 바뀐 내용을 리뷰합니다. 그다음 워크트리의 오른쪽 패인에 리뷰 패널을 게시합니다. 패널에는 심각도별 발견 사항과 누른 채팅에 수정 초안을 쓰는 수정 버튼이 나오거나, 문제 없음 결과가 나옵니다. 에이전트를 고르려면 REVIEWER를, push할 때 리뷰하려면 WHEN을 바꾸세요.
automations-enable = 자동화 켜기
automations-update-to = { $version }(으)로 업데이트
automations-daemon-up = 데몬 실행 중
automations-start-daemon = 데몬 시작
automations-resume-all = 모두 다시 시작
automations-pause-all = 모두 일시 중지
automations-daemon-version = 데몬 { $version }
automations-daemon-uptime = 가동 { $duration }
automations-daemon-stopped = sheprd-automate { $version } · 데몬 실행 안 함
automations-all-paused = 일시 중지됨
automations-host-missing = 설치 안 됨
automations-host-unreachable = 연결할 수 없음
automations-host-daemon-down = 데몬 꺼짐
automations-host-update = 업데이트
automations-row-detail = { $schedule } · 오늘 토큰 { $tokens }
# $reason과 $why는 데몬의 원문입니다.
automations-no-trigger = 트리거 없음
automations-running = 실행 중
automations-awaiting = { $reason } · 승인 대기
automations-awaiting-new = 새로 생기거나 바뀜 · 승인 대기
automations-invalid = 불러오지 못함
automations-paused = 일시 중지됨
automations-disabled = 꺼짐
automations-failed = 실패: { $why }
automations-failed-unfinished = 실패: 실행이 끝나지 않았습니다
automations-next = 다음 { $when }
automations-runs-when-started = 시작하면 실행
automations-progress-step = { $steps }단계 중 { $step }단계 · { $elapsed }
automations-progress-starting = 시작하는 중 · { $elapsed }
# $mark는 ✓, ✕, –, … 중 하나이므로 그대로 둡니다.
automations-result = { $when } { $mark } { $took }
automations-result-running = { $when } { $mark }
automations-agents = 에이전트 { $count }개
automations-tokens = 토큰 { $tokens }
automations-interrupted = 중단됨
automations-caps = 한도: 실행마다 에이전트 { $agents }개 · 하루 토큰 { $tokens } · 실행마다 { $time }
automations-doing-approve = 승인하는 중…
automations-doing-pause = 일시 중지하는 중…
automations-doing-resume = 다시 시작하는 중…
automations-doing-run = 시작하는 중…
automations-doing-start = 데몬을 시작하는 중…
automations-doing-stop = 멈추는 중…
automations-action-failed = { $host }: { $error }
automations-group-needs-you = 확인 필요
automations-group-now = 지금
automations-group-next = 다음
automations-group-today = 오늘
automations-group-yesterday = 어제
automations-group-this-week = 이번 주
automations-group-older = 이전
automations-all-hosts = 모든 호스트
automations-recent-count = 최근 실행 { $count }번
automations-timeline-empty = 실행한 것도, 예약된 것도 없습니다.
automations-older-runs = 호스트마다 마지막 { $count }번의 실행을 보관합니다. 더 오래된 실행은 호스트에서 `sheprd-automate runs`로 보세요.
automations-review-reason = { $why } · 검토하고 승인
automations-review-new = 새로 생기거나 바뀜 · 검토하고 승인
automations-review = 검토
automations-page-gone = 이 스크립트가 호스트를 마지막으로 읽은 결과에 없습니다.
automations-run-number = 실행 #{ $run }
automations-earlier-lines = … 앞의 { $count }줄
automations-plan = 계획
automations-no-plan = 호스트가 이 스크립트의 계획을 세우지 못했습니다.
automations-recent-runs = 최근 실행
automations-tokens-days = 최근 { $days }일 토큰 · { $tokens }
automations-review-approve = 검토하고 승인
automations-run-now = 지금 실행
automations-stop-run = 실행 멈추기
automations-pause = 일시 중지
automations-resume = 다시 시작
automations-no-runs = 호스트의 최근 실행 중에 없습니다.
automations-reading-run = 실행을 읽는 중…
automations-hide-log = 로그 숨기기
automations-full-log = 전체 로그
automations-no-step = 시작한 단계가 없습니다.
automations-usage = 사용량
automations-usage-tokens = 토큰
automations-usage-cpu = CPU
automations-usage-memory = 최대 메모리
automations-usage-agents = 에이전트
automations-unknown = 알 수 없음
automations-step = { $summary } · { $took }
automations-step-exit = { $summary } · { $took } · 종료 코드 { $code }
automations-open-pane = 패인 열기
automations-worktree = 워크트리 { $worktree }
automations-reading-log = 로그를 읽는 중…
automations-log-truncated = 긴 로그의 끝부분입니다. 나머지는 호스트에 있습니다.
# $why의 키는 그대로 두고 각 갈래만 번역합니다.
automations-run-started = { $when } 시작, { $why ->
    [schedule] 일정에 따라
    [late] 데몬이 꺼져 있던 뒤 늦게
    [commit] 새 커밋에 따라
    [pull-request] 풀 리퀘스트 상태가 바뀌어
   *[manual] 직접 실행
}
automations-run-trigger = 트리거 { $name }
automations-run-took = 걸린 시간 { $duration }
automations-run-running = { $duration } 동안 실행 중
automations-in-now = 지금
automations-in-minutes = { $minutes }분 뒤
# [0]은 숫자가 정확히 0일 때의 갈래입니다.
automations-in-hours = { $minutes ->
    [0] { $hours }시간 뒤
   *[other] { $hours }시간 { $minutes }분 뒤
}
automations-span-seconds = { $seconds }초
automations-span-minutes = { $minutes }분{ $seconds }초
automations-span-hours = { $hours }시간 { $minutes }분
automations-span-days = { $days }일
automations-size = { $unit ->
    [b] { $value } B
    [kb] { $value } KB
    [mb] { $value } MB
    [gb] { $value } GB
   *[tb] { $value } TB
}
automations-notify-failed = { $host }에서 { $name } 실패
automations-notify-unfinished = 실행이 끝나지 않았습니다
automations-notify-approval = { $host }에서 { $name }이(가) 승인을 기다립니다
automations-notify-approval-body = 실행하기 전에 자동화에서 계획을 검토하세요.
automations-approve-title = { $host }에서 { $name }을(를) 승인할까요?
automations-approve-note = 승인하면 정확히 이 내용으로 일정에 따라 실행됩니다. 파일이 바뀌면 다시 승인해야 합니다.
automations-approve-host = 호스트: { $host }
automations-approve-file = 파일: { $path }
automations-approve-content = 내용: sha256 { $hash }
automations-approve-no-plan = 호스트가 이 스크립트의 계획을 알려 주지 않아 검토할 것이 없으므로 여기에서 승인할 수 없습니다. 호스트에서 `sheprd-automate check`로 확인하세요.
automations-approve-confirm = { $host }에서 승인
automations-cancel = 취소
automations-close = 닫기
automations-enable-title = { $host }에서 자동화를 켤까요?
automations-update-title = { $host }의 자동화를 업데이트할까요?
automations-enable-note = 호스트의 홈 폴더 밖에는 아무것도 쓰지 않고, root로 실행하는 것도 없습니다.
automations-enable-checking = 호스트의 플랫폼을 확인하는 중…
automations-enable-installing = sheprd-automate를 복사하고 시작하는 중…
automations-enable-copies = 이 앱에서 { $platform }용 sheprd-automate { $version }({ $size }, sha256 { $hash }…)을 복사합니다.
automations-enable-into = 위치: ~/.local/share/herdr-automate/bin/{ $version }/herdr-automate, ~/.local/bin/{ $program }에서 링크합니다.
automations-enable-then-update = 그다음 실행 중인 자동화가 없으면 데몬을 멈추고(`sheprd-automate shutdown`) 새 데몬을 시작합니다(`sheprd-automate start`). 실행 중인 자동화가 있으면 업데이트는 거기서 멈춥니다. 자동화가 끝난 뒤 다시 시도하세요.
automations-enable-then-install = 그다음 `sheprd-automate install-service`로 사용자 서비스(Linux는 systemd 사용자 유닛, macOS는 launchd 에이전트)를 설치하고 데몬을 시작합니다.
automations-enable-confirm = { $host }에서 켜기
automations-update-confirm = { $host }에서 업데이트
automations-enabled = { $host }의 자동화가 켜졌습니다.
automations-enabled-said = { $host }: { $message }
automations-sync-to-hosts = 호스트에 동기화
automations-sync-done = { $name }을(를) 원격 호스트 { $count }대에 동기화했습니다.
automations-sync-partial = { $name }을(를) 호스트 { $ok }대에 동기화했습니다. { $failed }대는 실패했습니다.
automations-sync-none = sheprd-automate가 준비된 원격 호스트가 연결되어 있지 않습니다.
automations-approve-also-on = 같은 스크립트를 함께 승인할 호스트:
automations-pin-droplet = 드롭 자동화로 고정
automations-unpin-droplet = 고정됨
automations-droplets-heading = 드롭 자동화
automations-droplets-drop-hint = 놓으면 실행
automations-droplets-click-hint = 클릭하거나 놓기
automations-droplets-none-compatible = 이 항목을 받는 승인된 자동화가 없습니다.
automations-droplets-release-to-run = 놓으면 실행
automations-droplets-drop-to-run = 놓으면 { $target }에서 실행
automations-droplets-pick-one = 목록의 자동화 중 하나에 놓으세요.
automations-droplets-files = 파일 { $count }개
automations-palette-prefix = 자동화: { $name }
automations-menu-section = 자동화
