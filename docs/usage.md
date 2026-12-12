# Usage

Open **Usage** in the activity bar, or **Settings > Usage** on the phone apps,
to see what agents used and what it would cost. The section has four pages:

- **Cost** and **Tokens**: token usage over the last 24 hours, 7, 30, or 90
  days, from the agents' own session files. Both pages show the same cards.
  Cost leads with the estimated cost and Tokens with processed tokens.
- **Limits**: each signed-in service's plan limits on the selected computer,
  read by `sheprd-usage` (see [Usage providers](usage-providers.md)).
- **Machines**: each device's CPU and memory history (desktop only).

## What the Cost and Tokens pages show

- The plan limit closest to running out for each signed-in service.
- The span's estimated cost or processed tokens, its sessions and machines,
  and the change from the span before it.
- A chart per hour (24h) or local day, stacked by agent. Hover a bar on the
  desktop, or touch one on the phone, to read that bar's values.
- Each agent's share.
- Totals: processed tokens and tokens per active day, cache savings, cached
  and uncached input, tokens written to the cache, output including
  reasoning, and the share of tokens without a known price.
- Cost by type (input, cache read, cache write, output) and by speed
  (standard, fast), with the fast-mode premium.
- The shares by model, machine, and project, and the heaviest sessions.
  On the desktop, clicking a session opens its trace.

Pick **All machines** or one machine to filter everything. On the phones
this is the only picker on Cost and Tokens: **All machines** adds up every
paired computer, each machine counted once, and one machine is read from the
computer that counts it, since computers sync each other's traces. The You
page reads one computer's history, so it keeps a computer picker instead. A project is the
repository of a `worktrees/<repo>/…` directory, else the last component of
the session's working directory.

## Where the numbers come from

Usage is read from the [Traces](traces.md) index. Each model reply's token
usage is kept as one row with its time, model, speed, and token types:

| Agent | Record | Kept |
| --- | --- | --- |
| Claude Code | each assistant message's `usage`, once per message id | input, 5-minute and 1-hour cache writes, cache reads, output, thinking, `speed` |
| Codex | the change in `token_count`'s cumulative totals | uncached input, cached input, cache writes, output, reasoning |
| Pi, omp | each `usage` object | input, cache writes, cache reads, output |

Replies of subagents recorded in the parent's file count. Claude Code's
separate `subagents/` files are not read yet, so totals miss that share.

Sessions replicated from connected machines carry their usage, so a desktop
shows every machine it exchanges traces with. A source running an older build
sends none. After upgrading, each file indexed before usage was recorded is
read once more for its usage, in the background. About 500 session files took
20 seconds in a release build.

## Estimated cost

Cost is an estimate at each provider's public API prices: the table in
`crates/sheprd-traces/src/usage/price.rs`. It matches the longest model-name
prefix (`claude-sonnet-4-5-20250929` finds `claude-sonnet-4`). Anthropic cache
writes cost 1.25× input for 5 minutes and 2× for an hour. OpenAI and Google
bill them as input. Fast mode multiplies the model's prices where it applies.
Cache savings are cache reads priced as fresh input, minus what they cost.

Subscription plans don't bill this way: the estimate says what the same work
would cost on the API. A model the table doesn't know is **unpriced**. Its
tokens count everywhere except in cost, and the Unpriced tile shows their
share. Update the table when providers change prices or ship models.

## Credit ledger

Plans report only how full each limit window is, never a price per token. To
learn what each model and thinking level costs in plan credit, Sheprd keeps a
ledger on each computer: `traces/credit.sqlite3` in the state directory, beside
the index and never replicated. It holds two kinds of rows, kept for 60 days:

- **Plan reads:** every limit window's percentage each time the status bar
  reads plan usage (provider, account, window, reset time). When a chat's turn
  ends or its model or thinking level changes, the app also reads this
  computer's plans, at most once every 5 minutes per host. It reads in the
  background too, and never while a service is rate limiting it. Demo
  numbers are never recorded.
- **Prompt settings:** the model and thinking level each chat prompt was sent
  with, keyed by the agent's session id (the index's `native_id`). Agents'
  own session files don't record the thinking level, so this is the only
  record of it.

```sh
sheprd-acp traces credit --days 7
sheprd-acp traces credit --days 1 --json
sheprd-acp traces credit --factors
sheprd-acp traces credit --factors --json
```

`--days` is 1 to 60 (default 30). `--json` prints `{"reads": [...], "turns": [...]}`,
oldest first, at most 10,000 of each. Times are Unix milliseconds.

## Plan credit estimates

`sheprd_traces::credit::learn` lines the ledger up with this computer's
per-reply token usage from the last 14 days. Replies from other machines are
left out, because they may use another account. Between two reads of a
provider's 5-hour window, the window moved by some percent and the replies cost
some API dollars. Across those stretches the fit solves

`moved% ≈ Σ weight(model) × dollars(model) + idle × hours`

with every weight non-negative. A weight is the percent of the window one API
dollar of that model uses. `idle` absorbs use the index can't see, such as
the web app or another computer. A model counts as measured after $2 of its
replies over 4 stretches. Until then it uses its provider's average, and the
provider's average needs 5 stretches with work in them. Stretches across a
reset or longer than 6 hours are left out.

A thinking level changes how much a model writes, not its price. Its scale is
the average output per reply at that level over the provider's average,
measured once 30 replies ran at it. Before that it uses a default (low 0.6×,
high 1.6×, xhigh 2.4×, max 3.2×). A prompt's estimate is the provider's
average reply, with output scaled by the level, priced for the model, times
replies per prompt, times the model's weight. A factor divides two such
estimates within one provider. Providers' credits differ, so factors across
providers aren't shown.

In a chat, a line under the composer shows, in every layout:

- the estimated cost of one prompt at the chosen model and thinking level;
- what this chat has used;
- what the last hour used, from the plan's own reads.

Amounts are a percent of the 5-hour window once the provider is fitted, and
API dollars before that. The tooltip says which, and whether the model and
level are measured. The line has its own row, so it never crowds the model
and thinking buttons; a narrow chat truncates it. The model and thinking menus show each other choice's
factor against the current one: `0.3×`, or `~0.3×` while estimated.

Above the composer, a draft that reads as light work (short, or a
mechanical verb such as rename, commit, typo) suggests the smallest step down
that saves about half the credit. One that reads as deep work (investigate,
design, refactor, a very long draft) suggests the smallest step up. **Use**
switches the model. Nothing switches on its own. The app learns the estimate
again every 2 minutes on a background thread.

The phones read the same numbers with `POST /api/v2/chat/{pane}/credit`. The
body is `{"draft": "…"}`, at most 16 KB; it goes in the body rather than the
URL because it is the person's unsent words. The answer is `null` until the
chat's model is known, otherwise
`sheprd_traces::credit::chat::ChatCredit` as JSON:

- `prompt`, `chat` (`amount` and `dollars`), and `hour`: strings ready to show;
- `basis`: `measured`, `partly`, or `estimated`;
- `factors`: each other choice's label, by setting id, then choice id;
- `suggestion`: the setting and choice to send, the choice's name, and its
  factor.

The daemon keeps one learned estimate for 2 minutes and shares it across phones.

## Command line and phone API

```sh
sheprd-acp traces usage --range 30d
sheprd-acp traces usage --range 7d --host HOST_ID --json
```

`--range` is `24h`, `7d`, `30d` (the default), or `90d`. Days start at local
midnight. `--json` prints the same summary the phones read from
`GET /api/v2/usage/activity?range=30d&tz=MINUTES&host=HOST_ID`, where `tz` is
the phone's offset from UTC. The daemon reads its computer's index read-only;
without an index the summary is empty. Times are Unix milliseconds and costs
are US dollars.

The computer groups replies by session, chart interval, model, and speed
before sending the summary. The phone never downloads the session history
for Cost or Tokens. On iPhone and iPad, if the connection changes during
a read, the screen requests the summary on the new connection and ignores
late answers from the old one.

### Sharing the cost

The phones' **Cost** and **Tokens** pages share a cost card of exactly what
the page shows, one machine or every machine added up. The phone posts the
summary it shows to a computer, which draws it:

```sh
POST /api/v2/usage/activity/card
{"design": "receipt", "summary": { ...the activity summary... }}
```

The answer is a PNG whose `X-Sheprd-Card-Design` header names the design
drawn. `design` is `classic` (the default) or `receipt`. Every summary field
defaults when missing. A body over 1 MiB, a series over 400 points, or an
unknown design is refused with 400. Lists are cut to 24 entries and names to
64 characters before drawing:

| Design | Size | What it shows |
|---|---|---|
| Classic | 1200 × 675 | The estimated cost large, tiles (tokens processed, sessions, top model, agents, machines, cost a day), a bar per point stacked by agent, and a persona |
| Receipt | 1080 × 1350 | A token receipt itemizing models (tokens, cost), input, output and cache subtotals, the total, and a barcode of the series |

The persona is read from the numbers (*Token Tycoon*, *Speed Runner*,
*Polyglot*, *Cache Whisperer*, *The Builder*). Cost cards name models and
agents, never a project or session. One renderer
(`sheprd_traces::usage::card`) draws them, sharing the You cards' fonts.

```sh
sheprd-acp traces usage --range 30d --card cost.png --design receipt
```

`--card` writes the card and prints the X link, whose text reads like "My
last 30 days with Sheprd: $1,234 of tokens (182M) across 412 sessions,
mostly Claude Opus 4.5. https://sheprd.org".

## Your own use

The Usage section's **You** page shows it, over 7, 30, 90 or 365 days:
leverage, your hours and your agents', prompts, new worktrees and your
streak, each against the span before. It also shows your hours and your
agents' for each day, prompts by hour of the day, a square for every day
over 90 and 365 days, your prompts and what the app counted, and the
devices, agents, models, projects, and commands you used most. It reads
again once a minute while it is open. The clicks and keys it shows include
what the app counted since it last saved them.

`sheprd-acp traces habits` summarizes your own use rather than the agents'
tokens: prompts you sent, from which device, words, images, active days and
streaks, prompts by hour, agents, models, projects, and new worktrees. It
reads the same traces index, so every session the index holds already
counts, back to its oldest prompt (`history_since`). Nothing needs a
separate backfill.

```sh
sheprd-acp traces habits --range 365d
sheprd-acp traces habits --range 30d --host HOST_ID --json
```

### Sharing on X

**Share on X** sits in the Usage header on every page, on the desktop and
in the phones' Usage bar, and always shares the You span picked (the You
page's range). It opens a picker of card designs, each previewed as the card
it shares; the one picked last is marked next time:

| Design | Size | What it shows |
|---|---|---|
| Classic | 1200 × 675 | Leverage, six tiles, a bar per day, and a persona |
| Receipt | 1080 × 1350 | A till receipt itemizing the span, totalling its leverage, with a barcode of its days |
| Story | 1080 × 1920 | A portrait card for phone stories: the persona and leverage, large; snow when the span ends in December |
| Grid | 1200 × 675 | A square per day, like a contribution graph, over the main totals |

The persona is read from the numbers (*The Conductor*, *Night Owl*, *Early
Bird*, *Couch Commander*, *On a Streak*, *The Builder*). Cards and their
text hold only totals, never a project, model, or prompt. One renderer
(`sheprd_traces::habits::card`) draws them everywhere, so desktop and phones
share the same cards.

Every card includes **a day with Sheprd**: your estimated hours per day,
averaged over the days since your history began (`daily` in the summary).
Days before your first prompt the index holds, such as before you installed
Sheprd, never pull the average down.

- **Desktop:** X's post link can't carry an image, so the card is copied
  to the clipboard and saved to Downloads as
  `Sheprd-You-30d-receipt-DATE.png`. X then opens with the text filled in,
  and a toast says to paste the card.
- **iPhone and Android:** the phone fetches the card from its computer
  (`GET /api/v2/usage/you/card?range=30d&tz=MINUTES&design=receipt`, a PNG;
  `design` is `classic` by default, and the `X-Sheprd-Card-Design` response
  header names the design drawn) and opens the share sheet with the image
  and text, so X gets both. A computer whose Sheprd predates the designs
  sends no header and draws Classic whatever is asked, so the phones show
  "Update Sheprd on this computer" for the other designs rather than the
  wrong card. To share exactly what the You page shows, including every
  computer added up, the phone posts it instead:
  `POST /api/v2/usage/you/card` with
  `{"design": "receipt", "summary": { ...the You summary... }}`. The answer
  has the same headers. Every summary field defaults; a body over 1 MiB or
  over 366 days is refused with 400, lists are cut to 24 entries, names to
  64 characters, and `hours` to 24. Android goes straight to X when it is
  installed. Demo mode shares bundled sample cards.
- **Command line:** `sheprd-acp traces habits --card FILE --design receipt`
  writes the card and prints the X link.

The text reads like "My last 30 days with Sheprd: 2,876 prompts, 2.4×
leverage (387 agent hours to my 164), 5.5 h a day, a 30-day streak.
https://sheprd.org".

On the command line, `--range` is `7d`, `30d` (the default), `90d`, or
`365d`. Days start at local midnight. The command counts only prompts a person typed. It skips
what agents record as user messages without a person writing them: task
notifications, slash commands and their output, a compacted conversation's
summary, and automated reviews. A prompt sent from Sheprd is stored as
several blocks: Sheprd's note, your text, any added context, and attached
files. These count once, and the note says whether the prompt came from the
desktop, the phone, or a terminal.

`--json` prints the same summary the phones' You pages read from
`GET /api/v2/usage/you?range=30d&tz=MINUTES&host=HOST_ID`, where `tz` is the
phone's offset from UTC in minutes and `host`, optional, keeps one machine's
sessions. The summary's `host` echoes the machine it was filtered to, or is
null. `hosts` lists every machine with prompts in the span whatever `host`
chose, most first, as `{"id", "label", "prompts"}`, labelled as the Cost
page labels machines. Phones use both to add up several computers' histories
counting each machine once; a computer from before the filter sends neither.
The daemon reads its computer's index read-only, and the app's counts from
the same state directory. Without either the summary is empty. Times are
Unix milliseconds, and project counts are agent milliseconds.

The hours are estimates. Your time is the time since your previous prompt,
at most 10 minutes per prompt. An agent's time is the sum of pauses between
its events, each up to 10 minutes. A pause that ends at your next prompt
doesn't count. Agent time adds up across sessions that run at once, and
leverage is agent time divided by yours. A worktree counts on the day of
its first indexed session, and sessions in a worktree's subdirectories
count for the worktree.

The app counts what no agent log holds: clicks, keystrokes, keystrokes that
ran a shortcut, commands run from shortcuts, menus, or the palette, and how
far the pointer moved inside Sheprd's windows. It keeps only counts, never
which keys were pressed or where. It adds them to
`$XDG_STATE_HOME/herdr/gpui/habits/counts.json` about once a minute and
when it quits; on macOS and Linux that is
`~/.local/state/herdr/gpui/habits/counts.json` unless `XDG_STATE_HOME` is
set. The file is private and keeps at most 800 days. These counts start on
the day the app first ran with them, given as `app.since`. Pointer travel
assumes 100 points an inch.

## Native captures

```sh
cargo build -p sheprd-gpui --features mockup,integration-test
HOME=$(mktemp -d) HERDR_TEST_USAGE_ONLY=1 \
  HERDR_TEST_USAGE_CAPTURE=/tmp/usage-shots/usage \
  target/debug/sheprd --sidebar-test
```

This saves the Cost page in dark and light themes, the Tokens page, a
narrow window, and the You page (`you-*`) in the same themes and widths,
drawn from made-up summaries. It never reads a person's sessions.
