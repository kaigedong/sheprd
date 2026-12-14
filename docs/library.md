# Library

Open **Library** in the activity bar, or run `sheprd ui panel library`, to find
anything you and your agents sent each other in chats: pictures and videos,
live HTML pages, files, and links, newest first, from this computer and every
computer it is connected to. On a phone, the same Library opens from Home's
search.

Each item keeps the agent's caption, the chat it was sent in, the agent, the
computer, and the repository. Search looks in all of them. **All**, **Media**,
**Mockups**, **Files**, and **Links** narrow the list, as do the computer,
repository, and sender menus. **Show in Chat** goes back to the chat while it
is still open. On iPhone and iPad, it follows the thread even if its pane
changed and reveals the original message when it is in the phone's chat
history. A chat's side rail lists its own latest items under **Shared
here**. A picture there opens over the chat, newest first: the left and right
arrow keys show the chat's others, and Escape closes it.

On desktop, click a picture in the grid or the inspector to view it inside
Sheprd. Use **Left** and **Right** or the thumbnails along the bottom to
browse pictures in the current search and filters. **Actual size** lets you
scroll around a large screenshot. **Fit** shows the whole picture again.
Press **Escape** or click the close button to return. Click a card’s caption
or its **Details** button in Compact mode to see details without opening the
viewer.

## What is kept

- Pictures you or an agent sent, with the caption an agent gave them.
- Files you attached to a prompt, and files an agent linked in a paragraph of
  their own, which chats draw as a card.
- `html` blocks in an agent's message, which chats run as a live page.
- `http` and `https` links in an agent's messages. Links in your prompts, in
  tool output, and in code blocks are left out, and so is any link that holds a
  password or what looks like a secret. A link sent several times is listed
  once, with a count.

Only Sheprd chats are recorded (`sheprd-acp`). An agent running in a plain
terminal is not. The first time the library opens it also takes in the chat
threads Sheprd already kept; a file they linked that has since been deleted is
left out.

On iPhone, iPad and Android, tap **Play** on a video in an agent’s reply.
Use a Markdown link in its own paragraph, such as
`[Walkthrough](</Users/me/Movies/short demo.mp4>)`. The app looks up the
video in the chat computer’s Library and downloads it on tap. Update Sheprd
on that computer to use Play in chat. The computer matches the conversation,
reply and path against saved items. It never opens a path supplied by the
phone. Repeated clips still have one Library item, with a local index of up
to 50,000 video cards. Older versions kept only the latest reply for each
item, so earlier links from before the update may need the Library.

iPhone and iPad open the Library viewer with Save and Share. On Android, choose
**Play** in the Library or tap the video in chat to watch it inside Sheprd.

Shared video files also open in the player. When web links open in Sheprd,
direct HTTPS movie and HLS links play there too. Ordinary web pages and
links set to open externally keep their usual behavior. Playback depends
on the device’s supported formats. To watch a file that was never sent in
chat, open [workspace Files](mobile-worktree-files.md).

## Where it lives

One private SQLite file per computer and user, `library/library.sqlite3` in
Sheprd's state directory, with the copies beside it in `library/copies`. A file
up to 25 MB is copied, so it can still be opened after the original is
deleted. A larger one is only referred to, and opens while the original is
unchanged. Copies take 2 GB at most: past that, the oldest go first. Opening one hands
the other program a second copy, so editing it leaves the library's alone;
those take 256 MB at most. The newest
50,000 items are listed.

Sheprd reads each connected computer's items and thumbnails over the connection
it already has (`sheprd-acp library export`), every 30 seconds, along with what
that computer read from others. They stay listed while it is offline. The
files themselves stay where they were sent and are fetched when you open one,
so that needs their computer to be connected. A computer needs a `sheprd-acp`
with the `library` command; an older one is named on the page.

## Previews of pages and links

Pictures get a thumbnail as they are kept. An HTML page has no picture until it
shows: the first time a chat draws one live (macOS and Linux X11), Sheprd takes
a picture of its top left corner and keeps it as the page's thumbnail. A link
gets the picture its site gives for links to it (`og:image`, else
`twitter:image`) once a chat's **Shared here** lists it. Asking a site tells it
this computer's address, so only public sites are asked, never this computer
or its networks, redirects included, with no cookies and bounded answers.
Settings > Chat > **Link previews** (`chat.link_previews`, on by default) turns
that off. A preview made on any computer reaches the others, like any
thumbnail.

In **Shared here**, pictures and pages are cards, a page marked **HTML**. The
newest link with a preview shows it large above its line, and older ones show
it small at the right of theirs.

## Purging old files

**Purge…** shows how much the copies older than 30, 90, or 180 days or a year
take on this computer and each connected one, and removes them once you
confirm. Captions, thumbnails, and links stay listed, marked as purged. The
original files are never touched. A computer that does not answer is named, and
keeps its copies.

## Command line

```sh
sheprd library [list] [--kind media|mockup|file|link] [--from me|agents] [--repo NAME] [--limit N]
sheprd library search glass pill
sheprd library path ITEM
```

These run on this computer's library without the app; `--json` prints every
field.
