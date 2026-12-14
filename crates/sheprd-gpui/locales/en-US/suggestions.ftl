# Suggestions: what the app proposes to do next outside any prompt.

suggestions-away-title = Ask an agent what needs you next
suggestions-away-reason = { $hours ->
    [one] You were away for an hour
   *[other] You were away for { $hours } hours
}
suggestions-away-prompt = Tell me what I need to do next, looking at all the pull requests I worked on in the past day and what is blocking them.
suggestions-usage-title = Look at your usage
suggestions-usage-reason = Today's tokens are { $times }× a usual day's
suggestions-start-agent = Start { $agent }
suggestions-start = Start agent
suggestions-open = Open { $panel }
suggestions-later = Later
suggestions-later-hint = Hide it for 4 hours
suggestions-dismiss = Dismiss
suggestions-dismiss-hint = Dismiss it; it is not suggested again today
suggestions-prompt-quote = “{ $prompt }”
suggestions-starting = Starting { $agent }…
suggestions-no-agent = No agent can start a chat on this device
suggestions-panel-no-bar = { $panel } shows in the activity bar; turn it on in Settings > Sidebar, or leave zen mode
suggestions-panel-hidden = { $panel } is turned off; turn it on in Settings > Sidebar
suggestions-chip = { $count ->
    [one] One suggestion waiting for you
   *[other] { $count } suggestions waiting for you
}
suggestions-list-title = Suggestions
