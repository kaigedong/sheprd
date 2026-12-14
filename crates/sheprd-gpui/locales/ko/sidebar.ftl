# 터미널 옆 사이드바: 제목, 행, 바닥글, 간결한 레일입니다.
# 워크스페이스, 브랜치, 에이전트, 기기 이름은 사용자와 데몬의 것이라 번역하지 않습니다.

sidebar-header-spaces = 스페이스
sidebar-header-devices = 기기
sidebar-header-agents = 에이전트
sidebar-label = 사이드바
sidebar-workspaces-label = 워크스페이스
sidebar-devices-label = 기기
sidebar-agents-label = 에이전트
sidebar-collapse-all-hosts = 모든 호스트 접기
sidebar-expand-all-hosts = 모든 호스트 펼치기
sidebar-pause-all-but-local = 로컬 외 모두 일시 정지
sidebar-resume-all-remote = 모든 원격 호스트 다시 시작
sidebar-no-agents = 에이전트 없음
sidebar-no-matching-agents = 맞는 에이전트 없음

sidebar-new = 새로 만들기
sidebar-new-workspace = 새 워크스페이스
sidebar-menu = 메뉴
sidebar-menu-label = 메뉴

sidebar-sort-grouped = 묶음별
sidebar-sort-priority = 우선순위
sidebar-agents-sort = 에이전트 정렬: { $sort }
sidebar-agents-view = 에이전트: { $view }

sidebar-status-working = 작업 중
sidebar-status-blocked = 입력 대기
sidebar-status-done = 완료
sidebar-status-idle = 유휴
sidebar-status-closed = 닫힘
sidebar-status-unknown = 알 수 없음
sidebar-word-age-days = { $count }일
sidebar-word-age-hours = { $count }시간
sidebar-word-failed = 실패
sidebar-word-hours = { $hours }시간 { $minutes }분
sidebar-word-minutes = { $count }분
sidebar-word-now = 지금
sidebar-word-permission = 권한
sidebar-word-question = 질문
sidebar-word-running = { $count }개 실행 중
sidebar-word-sign-in = 로그인
sidebar-word-starting = 시작 중
sidebar-word-under-minute = <1분

sidebar-spoken-separator = {", "}
sidebar-spoken-linked-worktree = 연결된 워크트리
sidebar-spoken-closed-folder = 닫힌 폴더
sidebar-spoken-shared-checkout = 기본 체크아웃 공유
sidebar-spoken-shared-checkout-contended = 작업 중인 에이전트와 기본 체크아웃 공유
sidebar-spoken-connected = 연결됨
sidebar-spoken-disconnected = 연결 끊김
sidebar-spoken-working = { $count } 작업 중

sidebar-rail-in = { $place }의 { $name }
sidebar-rail-status = { $text } ({ $status })
sidebar-rail-host = { $host }: { $text }
sidebar-rail-collapsed = { $host } (접힘)

# $noun의 키는 그대로 두고 각 갈래만 번역합니다.
sidebar-origin-local = 이 컴퓨터
sidebar-origin-ssh = SSH 호스트
sidebar-origin-tailscale = SSH로 연결한 Tailscale 호스트
sidebar-origin-relay = SSH로 연결한 릴레이 호스트
sidebar-origin-wsl = WSL 배포판
sidebar-origin-cloud = { $provider } { $noun ->
        [VM] VM
        [container] 컨테이너
        [sandbox] 샌드박스
        [sprite] 스프라이트
        [workspace] 워크스페이스
       *[machine] 머신
    }
sidebar-origin-cloud-ssh = SSH로 연결한 { $provider } { $noun ->
        [VM] VM
        [container] 컨테이너
        [sandbox] 샌드박스
        [sprite] 스프라이트
        [workspace] 워크스페이스
       *[machine] 머신
    }

sidebar-workspace-move-not-sent = 워크스페이스 이동을 보내지 못했습니다: { $error }

sidebar-primary = 기본
sidebar-spoken-muted = 알림 꺼짐
sidebar-pull-request-unopened = +PR
sidebar-pull-request-stacked = { $number } { $position }/{ $size }
sidebar-group-all = 모든 그룹
sidebar-agents-group = 에이전트 그룹: { $group }
sidebar-coordinator-row = 코디네이터: { $row }
sidebar-origin-created-from = { $identifier }에서 만듦: { $title }
sidebar-origin-created-from-id = { $identifier }에서 만듦
sidebar-shared-checkout-hint = 연결된 워크트리가 아닙니다. { $workspace } 워크스페이스와 같은 폴더에서 작업하므로 둘 다 같은 파일과 브랜치를 봅니다. 따로 워크트리를 만들려면 마우스 오른쪽 버튼으로 클릭하세요.
sidebar-shared-checkout-contended-hint = 에이전트가 이곳과 { $workspace } 워크스페이스에서 같은 폴더로 동시에 작업합니다. 서로의 변경을 덮어쓸 수 있습니다. 따로 워크트리를 만들려면 마우스 오른쪽 버튼으로 클릭하세요.
sidebar-agent-watching = 게스트 { $count }명이 이 공유 세션을 보고 있습니다
sidebar-herdr-app-read-only-hint = Herdr 앱이 관리합니다(읽기 전용). 새 탭과 분할은 Herdr 앱에서 여세요.
sidebar-merge-hosts-merged = 합침
sidebar-merge-hosts-by-host = 호스트별
sidebar-merge-hosts-merged-hint = 모든 호스트의 프로젝트를 중복 없이 보는 중(클릭하면 호스트별로 묶음)
sidebar-merge-hosts-by-host-hint = 호스트별로 묶는 중(클릭하면 모든 호스트를 프로젝트별로 합침)
sidebar-monitors-running = 모니터 { $count }개 실행 중
sidebar-older-worktrees = 이전 워크트리 { $count }개
sidebar-host-paused = 일시 정지
