# Review services (Greptile, a self-hosted reviewer, or any compatible
# server): the dense severity feed in the ACP chat right pane.

reviews-rail-issues = Review issues
reviews-rail-compact = Reviews
reviews-rail-open-count = { $count } open
reviews-rail-confidence = Confidence { $score }/5
reviews-rail-confidence-from = { $service } { $score }/5
reviews-rail-loading = Loading…
reviews-rail-incomplete = Findings unavailable
reviews-rail-sign-in-again = Sign in again
reviews-rail-pr = PR #{ $number }
reviews-rail-trigger = Review
reviews-rail-triggering = Queuing…
reviews-rail-fix-all = Fix all
reviews-rail-refresh = Refresh
reviews-rail-more = +{ $count } more
reviews-rail-sources = Reported by { $services }
reviews-rail-resolved = { $count } resolved
reviews-trigger-queuing = Queuing review for PR #{ $number }…
reviews-trigger-queued = Queued { $service } review for PR #{ $number }.
reviews-trigger-no-pr = No GitHub or GitLab pull request found for this chat.
reviews-trigger-no-service = No signed-in review service can queue reviews. Set one up in Settings > Providers > Review services.
reviews-trigger-failed = Could not queue { $service } review: { $error }
