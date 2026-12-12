# 앱 업데이트에서 릴리스마다 무엇이 바뀌었는지 보여 줍니다. 버전과 변경 내용은 GitHub에서 온 데이터입니다.
changelog-added = 추가
changelog-changed = 변경
changelog-fixed = 수정
changelog-security = 보안
changelog-recent = 최근 변경 사항
changelog-beta = 베타, { $when }
changelog-stable = 정식, { $when }
changelog-summary = { $count ->
    [0] { $when } · 앱 변경 없음
   *[other] { $when } · 변경 { $count }개
}
changelog-running = 지금 실행 중
changelog-had = 이전에 쓰던 버전
changelog-nothing = 데스크톱 앱에는 바뀐 것이 없습니다. 이 릴리스에는 휴대폰 앱, 빌드, 문서 작업만 있습니다.
changelog-omitted = GitHub에 변경 { $count }개가 더 있습니다.
changelog-loading = 바뀐 내용을 불러오는 중…
changelog-failed = 바뀐 내용을 불러오지 못했습니다: { $error }
changelog-retry = 다시 시도
changelog-github = GitHub에서 열기
changelog-all = 모든 릴리스
changelog-releases = 릴리스 목록
