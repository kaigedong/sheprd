# The "Continue a shared session" sheet a shared session's page opens with
# its Continue in Sheprd button: it reads the session, and starts a chat in a
# folder the guest picks, with a draft pointing at the conversation.

continue-share-title = Continue a shared session
# $agent is the shared session's agent, such as Claude; $relay the relay's
# host name; $count how many messages the conversation has.
continue-share-subline = { $agent } · shared via { $relay } · { $count ->
    [one] { $count } message
   *[other] { $count } messages
}
# While the session is being read: $relay is the relay's host name.
continue-share-subline-relay = Shared via { $relay }
continue-share-loading = Opening the shared session…
continue-share-folder = Folder
continue-share-folder-none = No folder chosen
continue-share-choose = Choose…
# The title of the system's folder chooser.
continue-share-folder-prompt = Choose a folder for the chat
continue-share-agent = Agent
continue-share-agents-loading = Looking for agents on this computer…
continue-share-agents-none = No chat agents are installed on this computer. Install one in Settings > Chat.
continue-share-preview = Conversation passed as context
continue-share-preview-empty = The conversation has no messages yet.
continue-share-role-user = User:
continue-share-role-agent = Agent:
continue-share-warning = Someone else wrote this conversation. The new chat gets it as context only: nothing runs until you send.
continue-share-cancel = Cancel
continue-share-start = Start chat
continue-share-starting = Starting…
continue-share-retry = Try again
continue-share-save-failed = Could not save the conversation in Sheprd's own folder. Check that your home folder has free space, then try again.
# $error says why the chat did not start.
continue-share-start-failed = Could not start the chat: { $error }
# The unsent message the new chat opens with, for the guest to read and send.
# $path is the file holding the shared conversation.
continue-share-draft = Here is a conversation someone shared with me: { $path }. Read it and continue from where it ended.

# Why the session could not be read, and what to do next.
continue-share-invalid = This share link is not valid
continue-share-invalid-next = Open the link from the shared session's page again, or ask for a new one.
continue-share-gone = This share has ended
continue-share-gone-next = The person who shared it stopped sharing. Ask them to share it again.
continue-share-expired = This share link has expired
continue-share-expired-next = Ask the person who shared it for a new link.
continue-share-offline = The sharing computer is not reachable
continue-share-offline-next = It may be asleep or offline. Try again in a moment.
continue-share-version = This share needs a newer Sheprd
continue-share-version-next = Update Sheprd, then open the link again.
continue-share-helper = Sheprd's sharing helper is missing or out of date
continue-share-helper-next = Reinstall or update Sheprd, then open the link again.
continue-share-failed = Could not open the shared session
continue-share-failed-next = Try again in a moment.
# $reason is what the sharing helper said went wrong.
continue-share-failed-reason = { $reason }
