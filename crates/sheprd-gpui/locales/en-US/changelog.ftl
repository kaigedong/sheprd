# What each release changed, in App Updates. Versions and the changes
# themselves come from GitHub and stay as written.

# A change's kind, in a narrow column beside it.
changelog-added = New
changelog-changed = Changed
changelog-fixed = Fixed
changelog-security = Security

# One entry for all beta builds since the last stable release.
changelog-recent = Recent
# $when is how long ago the release came out ("2 hours ago").
changelog-beta = Beta, { $when }
changelog-stable = Stable, { $when }

# Under a version in the list. $when is how long ago it came out, or one of
# the two messages below.
changelog-summary = { $count ->
    [0] { $when } · no app changes
    [one] { $when } · 1 change
   *[other] { $when } · { $count } changes
}
# The version that is running.
changelog-running = Running now
# The version that ran when this dialog was last opened.
changelog-had = You had this

# Shown for a release whose changes are all outside the desktop app.
changelog-nothing = Nothing changed in the desktop app. This release only has phone, build, or documentation work.
changelog-omitted = { $count ->
    [one] 1 more change is on GitHub.
   *[other] { $count } more changes are on GitHub.
}
changelog-loading = Loading what changed...
changelog-failed = What changed could not be loaded: { $error }
changelog-retry = Try Again
changelog-github = Open on GitHub
changelog-all = All releases
# Names the list of versions for screen readers.
changelog-releases = Releases
