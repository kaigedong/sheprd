# Agent chats: the layouts they draw in, where the new-chat launcher sits,
# and everything a chat pane shows.

chat-layout-timeline = Timeline
chat-layout-bubbles = Bubbles
chat-layout-terminal = Terminal
chat-layout-document = Document
chat-layout-cards = Cards
chat-layout-imessage = iMessage
chat-layout-ia = iA
chat-layout-opencode = OpenCode
chat-status-commands = commands
chat-launcher-agent = Agent button
chat-launcher-plus = On + hover
chat-launcher-beside = After +
chat-launcher-leading = Before tabs
chat-launcher-trailing = Right end
chat-launcher-button = One button
chat-launcher-off = Off

# How an agent's HTML block starts out (Settings > Chat).
# The looks of the views agents show in a chat.
chat-component-look-auto = Auto
chat-component-look-quiet = Quiet
chat-component-look-card = Card
chat-component-look-tiles = Tiles
chat-component-look-instrument = Instrument
chat-html-render-always = Always
chat-html-render-never = Never
chat-html-render-default = On click

# A chat pane's header: the agent's state, the clients watching it, and the
# button back to the chat from the agent's own terminal.
chat-status-starting = Starting
chat-status-idle = Idle
chat-status-working = Working
chat-status-failed = Failed
chat-status-exited = Exited
# $status is one of the states above; $elapsed how long the turn has
# taken, such as "12s".
chat-status-elapsed = { $status } { $elapsed }
chat-needs-input = Needs input
# $count is how many windows show this chat.
chat-watching = { $count } watching
chat-reconnecting = Reconnecting…
# Shown in the header while a rested or cached transcript catches up to live.
chat-syncing = Syncing…
chat-share = Share
chat-sharing = Sharing
chat-sharing-watching = Sharing · { $count } watching
chat-vm-live = Live
# $kb is the size of the latest compressed frame in kilobytes.
chat-vm-live-size = Live · { $kb } KB
chat-vm-idle = Live · idle
chat-vm-slow = Eco
chat-vm-slow-size = Eco · { $kb } KB
chat-vm-paused = Paused
chat-vm-starting = Starting…
chat-vm-stopped = Stopped
chat-vm-mode-live = Live
chat-vm-mode-slow = Eco
chat-vm-pause = Pause
chat-vm-resume = Resume
chat-vm-expand = Expand
chat-vm-compact = Compact
# $kb is the size of the latest compressed frame in kilobytes.
chat-vm-frame-size = { $kb } KB
chat-vm-open-tab = Open Tab
# $name is the virtual machine's name.
chat-vm-connecting = Connecting to { $name }…
chat-display-offline = { $name } is offline
chat-display-unauthorized = Tap Allow USB Debugging on { $name }
chat-display-update-acp = Update sheprd-acp on this host to stream displays
chat-show-chat = Chat
chat-jump-to-end = Scroll to the latest message
chat-jump-waiting = New output below
chat-pinned-prompt = Go to this prompt

# The center of a connected chat before its first message arrives.
chat-empty-starting-title = Starting your agent
chat-empty-starting-hint = Your agent is getting ready. Its replies will appear here.
chat-empty-working-title = Your agent is working
chat-empty-working-hint = Its first reply will appear here.
chat-empty-ended-title = No conversation yet
chat-empty-ended-hint = The agent stopped before the conversation began.
chat-home-title = What should we work on?
chat-home-local = This computer
chat-home-here = Here
chat-home-worktree = New worktree
chat-home-hosts = Run on
chat-home-pair = Pair another computer…
chat-home-online = Online
chat-home-base = From { $branch }
chat-home-main-checkout = Main checkout
chat-home-creating = Creating worktree…
chat-home-setup = Setting up worktree…
chat-home-setup-failed = Worktree setup did not complete. Check the destination before trying again.
chat-home-starting = Starting { $agent }…
chat-home-sending = Sending prompt…
chat-home-unavailable = This checkout or chat is unavailable on the selected computer.
chat-home-launch-failed = Created { $path } but the chat failed to start. { $reason }
chat-home-timeout = Launch timed out. Check the destination before sending again.
chat-home-mode-mismatch = The new chat has different permissions. Your prompt was kept here.
chat-home-permissions = Permissions
chat-home-changing = Switching to { $mode }…
chat-home-cycle = Shift+Tab cycles modes
chat-home-ci = Fix failing CI
chat-home-fix = Investigate and fix the failing CI checks on { $branch } at { $commit }.
chat-home-review = Review PR { $id }
chat-home-review-prompt = Review pull request { $id } and summarize the findings here.
chat-home-handoff = Pick up handoff
chat-home-continue = Read handoff #{ $id } with `sheprd memory get { $id }` and pick up where it left off.
chat-home-recent = Recent in { $repo }
chat-empty-title = Start a conversation
chat-empty-prompt-hint = Ask a question or describe a task in the composer below.
chat-empty-terminal-hint = Type in the agent's terminal to begin a conversation.
chat-empty-read-only-hint = This chat cannot take prompts; its conversation will appear here.

# The composer.
chat-composer-placeholder = Message the agent — / for commands, Shift-Enter for a new line
chat-composer-closed = The agent cannot take prompts
chat-composer-restart = { $agent } exited — send a prompt to start it again
chat-read-only-hint = Continue this conversation in its terminal.
chat-reply-in-terminal = Reply in terminal
# The agent's suggested next messages, as chips above the composer.
chat-next-label = Next
chat-next-hint = ⌥-click to edit
# Offered after another agent took over the chat, which is handed the
# conversation only with a prompt, or after the person stopped a turn:
# sent as that prompt.
chat-next-continue = Continue where you left off
# Files copying to an SSH host before the prompt is sent. $host is its name.
chat-copying-files = { $count ->
    [one] Copying a file to { $host }…
   *[other] Copying { $count } files to { $host }…
}
chat-preparing-pictures = { $count ->
    [one] Preparing a picture…
   *[other] Preparing { $count } pictures…
}
# The file picker's button.
chat-files-attach = Attach
# $error says why, in the system's or the app's words.
chat-files-not-attached = Files not attached: { $error }
chat-image-not-attached = Image not attached: { $error }
chat-text-not-attached = Pasted text not attached: { $error }
chat-files-too-many = A prompt takes at most { $count } files
chat-files-copying = Files are still being copied; send once they are attached
chat-prompt-too-long = The prompt is longer than the agent accepts
chat-select-less = Select less text to copy
# $error is why the chat could not start.
chat-start-failed = The chat did not start: { $error }
# $error is why the terminal agent did not move into a chat.
chat-convert-failed = The agent did not move into a chat: { $error }

# The agent's terminal input under a chat that is shown in its terminal.
chat-input-awaiting-fit = Activate to fit agent input
chat-input-blocked = Question or approval pending · original agent input
chat-input-ready = Agent input · same session
chat-input-fit = Fit input
chat-input-compact = Compact input
chat-input-expand = Expand input

# Who said what, and what the agent is doing.
chat-you = You
chat-delivered = Delivered
chat-typing = typing…
chat-queued = Queued
chat-steering = Steering
chat-held = Held
chat-send-now = Send now
chat-steer-hint = Steer the current turn with this message
chat-working = Working
chat-working-writing = Writing
chat-working-thinking = Thinking
chat-working-waiting = Waiting for background work
# What the agent is doing now: one of the words above, or the step it runs.
chat-working-doing = { $doing }…
# What a running step works on, when it names a file.
chat-working-deleting = Deleting { $target }
chat-working-editing = Editing { $target }
chat-working-moving = Moving { $target }
chat-working-reading = Reading { $target }
chat-working-searching = Searching { $target }
# Steps running beside the one the working row names.
chat-working-more = +{ $count } more
# Steps running that the open list of them has no room for.
chat-working-hidden = { $count ->
    [one] { $count } more step not shown
   *[other] { $count } more steps not shown
}
# A step that waits on something by checking it again and again, such as a
# loop that sleeps between runs of `gh pr checks`, says what it waits for.
chat-poll-checks = Waiting for CI checks on #{ $number }
chat-poll-checks-any = Waiting for CI checks
# $run is a CI run's number.
chat-poll-run = Waiting for CI run { $run }
chat-poll-run-any = Waiting for a CI run
chat-poll-pull = Waiting on pull request #{ $number }
# $address is a server's host and path, such as localhost:8080/health.
chat-poll-address = Waiting for { $address }
chat-poll-path = Waiting for { $path }
# $command is the check the agent repeats, in its own words.
chat-poll-command = Waiting on { $command }
# Nothing says what for: the step only pauses.
chat-poll-pause = Waiting
# How often it checks, as "every 1m".
chat-poll-every = every { $interval }
# How long it has waited of the most the command lets it, as "8m 25s of 9m".
chat-poll-progress = { $elapsed } of { $limit }
chat-poll-minutes = { $minutes }m
chat-poll-hours = { $hours }h
chat-answer-cut = The rest of this answer is too long to show here; Copy takes all of it.

# Copy buttons and what their flash says.
chat-copy = Copy
chat-copy-message-done = Copied the message
chat-copy-answers-label = Copy answers
chat-copy-answers-done = Copied the answers
chat-copy-code-label = Copy code
# A code block's button that wraps its long lines, or stops wrapping them.
chat-code-wrap = Wrap
chat-code-unwrap = Unwrap
# An HTML block's buttons that switch between its source and its page.
chat-page-show-code = Show code
chat-page-render = Render webpage
chat-copy-code-done = Copied the code
chat-copy-diff-label = Copy diff
chat-copy-diff-done = Copied the diff
chat-copy-original-label = Copy original
chat-copy-original-done = Copied the original source
chat-copy-latex-label = Copy LaTeX
chat-copy-latex-done = Copied the LaTeX

# A tool call's card: its kind, where it stands, and its output.
chat-tool-read = Read
chat-tool-edit = Edit
chat-tool-delete = Delete
chat-tool-move = Move
chat-tool-search = Search
chat-tool-run = Run
chat-tool-think = Think
chat-tool-subagent = Sub-agent
chat-tool-fetch = Fetch
chat-tool-mode = Mode
chat-tool-other = Tool
chat-tool-state-pending = pending
chat-tool-state-running = running
chat-tool-state-done = done
chat-tool-state-failed = failed
chat-tool-state-stopped = stopped
# A sub-agent's steps.
chat-tool-steps = { $count ->
    [one] { $count } step
   *[other] { $count } steps
}
# A tool that asks the user questions.
chat-tool-ask-user = Ask user
chat-tool-more-lines = { $count ->
    [one] { $count } more line
   *[other] { $count } more lines
}
chat-tool-terminal-elsewhere = Terminal output shows in the program's own view
# $id is the terminal's identifier.
chat-tool-terminal = Terminal { $id }: output is available in the program's terminal view.
# Labels on their own lines around a file's text before and after a change.
chat-diff-before = Before:
chat-diff-after = After:
chat-diff-written-content = Written content (previous content unavailable):
# Items past the ones listed.
chat-more = and { $count } more

# The agent's answers to questions it asked, as Markdown.
chat-answers-preparing = Preparing answers…
chat-answers-record = Original record
# $number counts the questions from 1.
chat-question-number = Question { $number }
chat-question-answer = Answer
chat-question-truncated = … (answers truncated)

# Pages and pictures in a message.
chat-page-show = Show page
chat-page-open-in-browser = Open in browser
chat-page-hide = Hide
chat-page-html = HTML page
chat-page-html-lines = { $count ->
    [one] HTML page · { $count } line
   *[other] HTML page · { $count } lines
}
# An HTML page the agent is still writing in its reply.
chat-page-html-writing = { $count ->
    [one] Writing HTML page · { $count } line
   *[other] Writing HTML page · { $count } lines
}
chat-page-opening = Opening the page…
chat-page-opened = Opened the page in your browser
# $host is an SSH host's name.
chat-page-remote = That page is on { $host }; open it there to see it
chat-page-failed = The page could not be shown: { $error }
chat-page-add-result = Add result to message
chat-result-added = Added a result to your message; send it when ready
chat-result-no-composer = A result came in, but this chat has no message box to put it in
chat-luau-title = Luau component
chat-luau-run = Run component
chat-luau-starting = Starting…
chat-luau-paused = Paused to make room for other components
chat-luau-restart = Run again
chat-luau-failed = The component stopped: { $error }
chat-picture = Picture
chat-picture-web = A picture on the web
# $host is the web server the picture comes from.
chat-picture-web-warning = Loading it tells { $host } this machine's address
chat-picture-load = Load from { $host }
chat-visual-loading = Loading image…
# The two halves of a Mermaid or Graphviz diagram's switch: the drawn
# diagram, and the text it was drawn from.
chat-diagram-show-diagram = Diagram
chat-diagram-show-source = Source
chat-visual-image-failed = [image] { $error }
# A code block with no language named.
chat-code = Code
chat-diff = Diff
# $lines and $characters are the limits, already formatted.
chat-code-truncated = Preview limited to { $lines } lines and { $characters } characters per line; Copy code includes the full block.
chat-math-unavailable = Equation preview unavailable; original LaTeX is shown below.
chat-summary = Context summary
chat-summary-show = Show
chat-summary-hide = Hide

# The side rail: the agent's plan, the files it changed, and the pull
# requests it worked on.
chat-rail-mode-luau = Session (Luau)
chat-rail-mode-classic = Classic
chat-rail-plan = Plan
chat-rail-changed = Changed
chat-rail-pull-requests = Pull requests
chat-rail-subagents = Sub-agents
chat-rail-shells = Shells
chat-rail-tasks = Tasks
chat-rail-monitors = Monitors
chat-rail-running = { $count } running
chat-rail-ended = { $count } ended
chat-rail-status-working = working
chat-rail-status-running = running
chat-rail-status-watching = watching
chat-rail-status-done = done
chat-rail-stop = Stop { $what }
chat-rail-files = { $count ->
    [one] { $count } file
   *[other] { $count } files
}
# $done of $total steps of the agent's plan are done.
chat-plan-progress = Plan { $done }/{ $total }

# What still runs after a turn: sub-agents, background shells, and tasks.
chat-running-subagents = { $count ->
    [one] { $count } sub-agent
   *[other] { $count } sub-agents
}
chat-running-shells = { $count ->
    [one] { $count } shell
   *[other] { $count } shells
}
chat-running-monitors = { $count ->
    [one] { $count } monitor
   *[other] { $count } monitors
}
chat-running-tasks = { $count ->
    [one] { $count } task
   *[other] { $count } tasks
}
# $summary lists what runs, such as "2 sub-agents · 1 task".
chat-running-still = { $summary } still running
chat-running-what = What
chat-running-time = Time
chat-running-status = Status
chat-running-running = Running
chat-running-done = Done
chat-running-failed = Failed
chat-running-stopped = Stopped

# The agent's settings menu in the chat header.
chat-settings-search = Search…
chat-settings-hint = { $name }: { $value }
chat-settings-mode = Mode
chat-settings-agent = Agent
chat-settings-auto-accept = Auto-accept
chat-settings-auto-accept-on = Auto-accepting
chat-settings-auto-accept-off = Asks first
chat-settings-no-match = No match

# Cards and forms an agent's answer shows. $title is the action's own
# label, and $caption what pressing it does.
chat-form-action = { $title } · { $caption }
chat-form-draft = Add to message
chat-form-send = Send to agent
chat-form-read-only = Read-only transcript
# The range a slider takes.
chat-form-range = { $min } to { $max }
chat-form-not-ready = The agent is not ready to receive this form
chat-form-busy = Finish your current message before sending this form

chat-file-open = Open
chat-file-opening = Opening…
# Selects the attachment in Finder (macOS) or its folder elsewhere.
chat-file-reveal = Show in Finder
chat-file-reveal-folder = Show in Folder
chat-file-download = Download
chat-file-copy = Copy
chat-file-copied = File copied
chat-file-on-host = File on the agent’s computer

chat-viewer-previous = Previous
chat-viewer-next = Next
chat-viewer-copy = Copy
chat-viewer-download = Download
chat-viewer-copied = Image copied
chat-viewer-position = { $index } / { $total }
chat-asset-saved = Saved { $name }
chat-asset-save-failed = Could not save file: { $error }
chat-asset-no-save-dialog = Could not open the save dialog
chat-asset-copy-failed = Could not copy to the clipboard

chat-open-message-text = Open full message as a text file
chat-message-file-error = Could not save the message as a text file: { $error }
# A long message shown as a file: its line count, the toggle that unfolds
# its excerpt in place, and the lines only opening the file shows.
chat-message-lines = { $count ->
    [one] { $count } line
   *[other] { $count } lines
}
chat-message-show-more = Show more
chat-message-show-less = Show less
chat-message-more-lines = { $count ->
    [one] { $count } more line in the file
   *[other] { $count } more lines in the file
}

## The sign-in card over the composer when a chat's agent needs signing in.
chat-sign-in-title = Sign in to { $agent }
chat-sign-in-progress = Signing in to { $agent }…
chat-sign-in-failed = Signing in to { $agent } failed
chat-sign-in-open = Open sign-in page
chat-sign-in-cancel = Cancel
chat-sign-in-copy = Copy code
chat-sign-in-code = Code
chat-sign-in-untrusted = The sign-in page is not on the agent's own sites, so it was not opened: { $url }
chat-sign-in-cleared = The sign-in stopped waiting, so what you pasted for it was cleared from the message box.
chat-sign-in-paste = Paste the { $label } in the message box and press Enter.

# An action button whose link has expired, read by screen readers.
chat-button-expired = { $label }, expired
# The tooltip of an action button whose link has expired.
chat-button-expired-hint = This link has expired

chat-record-start = Record
chat-record-stop = Stop { $time }
chat-record-saving = Saving…
chat-record-saved = Recording saved
chat-record-failed = Recording failed
chat-record-reveal = Show file
chat-record-retry = Retry recording

chat-text-save = Save
chat-text-saving = Saving…
chat-text-modified = Unsaved changes
chat-text-open-error = Couldn’t open the text editor.
chat-text-conflict = The file changed on disk. Copy your edits before reopening it.
chat-text-save-error = Couldn’t save the file. { $error }
chat-text-edit-limit = Edit skipped. Text must fit within 128 KiB and contain no null characters.
chat-text-close = Discard unsaved changes?
chat-text-cancel = Keep editing
chat-text-discard = Discard
chat-file-outside = Open externally
chat-audio-play = Play
chat-audio-pause = Pause
chat-audio-error = Couldn’t play this audio. Try opening it externally.
