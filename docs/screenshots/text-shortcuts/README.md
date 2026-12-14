# Text shortcuts ordering and pinning

Historical captures from before **+** unified the desktop tools.

Native Linux X11 captures of the GPUI window showing ACP chat text shortcuts
with pinning and automatic/manual ordering (`Deploy check` pinned with 1 use,
`Run tests` 7 uses, `Carry on` 4 uses, `Review diff` 2 uses). All messages and
shortcuts are synthetic fixture data.

- [Composer shortcuts popover](composer-popover.png): the previous shortcuts
  popover over the composer with the pinned shortcut (`Deploy check`) at the
  top followed by unpinned shortcuts ordered most-used first.
- [Composer slash completions](composer-slash.png): typing `/` in the composer
  lists the pinned shortcut first, followed by unpinned shortcuts in usage
  order above the agent's own slash commands (`/review`, `/compact`).
- [Settings > Text Shortcuts (Most used)](settings.png): the **Order**
  segmented control (**Most used** / **Manual**), the `Pinned` badge, and
  **Pin** / **Unpin**, **Edit**, and **Delete** row actions.
- [Settings > Text Shortcuts (Manual)](settings-manual.png): switching **Order**
  to **Manual** reveals **Up** and **Down** buttons that reorder shortcuts
  within their pinned or unpinned group while keeping pinned items at the top.
