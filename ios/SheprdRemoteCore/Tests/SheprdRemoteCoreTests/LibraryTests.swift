import Foundation
@testable import SheprdRemoteCore
import Testing

struct LibraryTests {
    private static func item(
        _ id: String, at: Int64, kind: LibraryKind = .media, url: String? = nil, kept: Bool = true, host: String = "h",
        version: Int64 = 0
    ) -> LibrarySentItem {
        LibrarySentItem(id: id, kind: kind, at: at, url: url, kept: kept, host: LibraryHost(id: host, label: host), version: version)
    }

    private static func page(
        _ items: [LibrarySentItem], more: Bool = false, hosts: [String] = ["h"], media: Int = 0, here: LibraryHost? = nil
    ) -> LibraryListing {
        LibraryListing(
            items: items, more: more, counts: LibraryCounts(media: media), hosts: hosts.map { LibraryHost(id: $0, label: $0) }, here: here
        )
    }

    private static func ids(_ merge: LibraryMerge) -> [String] { merge.entries.map(\.id) }

    // MARK: Decoding

    @Test func aPageDecodesAndLeavesOutWhatItCannotRead() throws {
        let json = #"""
        {"items": [
          {"id": "B0000000-0000-4000-8000-000000000001", "kind": "link", "author": "agent", "at": 30, "title": "Relays",
           "url": "https://www.sheprd.org/relays/", "kept": false, "has_thumb": false, "host": {"id": "h", "label": "studio"},
           "agent": "claude", "chat": "Relay latency", "entry": 4, "session": "s", "shared": 3},
          {"id": "a0000000-0000-4000-8000-000000000002", "kind": "hologram", "author": "agent", "at": 20,
           "kept": true, "has_thumb": true, "host": {"id": "h", "label": "studio"}, "agent": "", "chat": "", "entry": 1, "session": "", "shared": 1}
         ], "more": true, "counts": {"media": 1, "mockup": 2, "file": 3, "link": 4},
         "hosts": [{"id": "h", "label": "studio"}], "repositories": ["sheprd"], "stored": {"files": 1, "bytes": 2}}
        """#
        let listing = try JSONDecoder().decode(LibraryListing.self, from: Data(json.utf8))
        let item = try #require(listing.items.first)
        #expect(listing.items.count == 1)
        #expect(item.id == "b0000000-0000-4000-8000-000000000001")
        #expect(item.address == "sheprd.org/relays")
        #expect(item.shared == 3)
        #expect(item.session == "s")
        #expect(item.entry == 4)
        let saved = try JSONEncoder().encode(item)
        #expect(try JSONDecoder().decode(LibrarySentItem.self, from: saved) == item)
        #expect(listing.counts[.link] == 4)
        // The next page starts after the item left out, not before it.
        #expect(listing.end == LibraryPlace(at: 20, id: "a0000000-0000-4000-8000-000000000002"))
    }

    @Test func aPageKeptOnThePhoneReadsBack() throws {
        let listing = DemoData.library(LibraryQuery())
        let copy = try JSONDecoder().decode(LibraryListing.self, from: JSONEncoder().encode(listing))
        #expect(copy == listing)
    }

    @Test func showInChatFollowsTheThreadEvenWithoutTheOriginalPane() throws {
        let json = #"""
        {"pane":"new","tab":"tab","title":"Renamed","status":"idle",
         "summary":{"connected":true,"status":{"state":"idle"},"questions":0,"thread_id":"thread"}}
        """#
        let live = try JSONDecoder().decode(Home.ChatRow.self, from: Data(json.utf8))
        var other = live
        other.pane = "old"
        other.summary?.threadID = "unrelated"
        var photo = Self.item("photo", at: 1)
        photo.session = "thread"
        photo.chat = other.title
        #expect(photo.chatIndex(in: [other, live], ownerKnown: true) == 1)
        photo.pane = "old"
        #expect(photo.chatIndex(in: [other, live], ownerKnown: true) == 1)
        #expect(photo.chatIndex(in: [other], ownerKnown: true) == nil)
        #expect(photo.chatIndex(in: [live, live], ownerKnown: true) == nil)
    }

    @Test func olderComputerNeedsAnUnambiguousPromptForAnImportedPhoto() throws {
        let json = #"""
        {"pane":"p1","tab":"tab","title":"Renamed","status":"idle",
         "summary":{"connected":true,"status":{"state":"idle"},"questions":0}}
        """#
        var live = try JSONDecoder().decode(Home.ChatRow.self, from: Data(json.utf8))
        var photo = Self.item("photo", at: 1)
        photo.chat = String(repeating: "a", count: 200)
        live.summary?.firstPrompt = String(photo.chat.prefix(79)) + "…"
        #expect(photo.chatIndex(in: [live], ownerKnown: true) == 0)
        #expect(photo.chatIndex(in: [live, live], ownerKnown: true) == nil)
        #expect(photo.chatIndex(in: [live], ownerKnown: false) == nil)
        photo.pane = "p1"
        #expect(photo.chatIndex(in: [live], ownerKnown: true) == 0)
    }

    @Test func restoredPictureUsesTheReplayedEntryEvenWhenSessionArrivesLater() throws {
        var transcript = Transcript(agent: "codex")
        #expect(transcript.displayID(forSaved: 31) == 31)
        let json = #"{"change":"session","session":{"id":"session","restored_entries":{"31":143}}}"#
        let change = try JSONDecoder().decode(Change.self, from: Data(json.utf8))
        try transcript.apply(change)
        #expect(transcript.displayID(forSaved: 31) == 143)
        #expect(transcript.displayID(forSaved: 200) == 200)
        let cached = try JSONDecoder().decode(Transcript.self, from: JSONEncoder().encode(transcript))
        #expect(cached.displayID(forSaved: 31) == 143)
    }

    @Test func jumpingToAPictureRevealsOnlyTheTurnsBackToItsMessage() {
        var entries = (1...12).map { Entry(id: EntryId(UInt64($0 * 10)), kind: .user(text: "Prompt", files: 0)) }
        let picture = ChatImage(data: "", mimeType: "image/png")
        entries.insert(Entry(id: 31, kind: .image(author: .agent, image: picture)), at: 3)
        let turns = ChatTurns.split(entries)
        let shown = TurnFilterState.expandedShownTurns(current: 5, allTurns: turns, jumpingTo: 31)
        let snapshot = ChatRowCache().snapshot(entries: entries, shownTurns: shown, filter: TurnFilterState())
        #expect(snapshot.hidden == 2)
        #expect(snapshot.rows.contains { $0.id == .entry(31) })
        #expect(TurnFilterState.expandedShownTurns(current: 5, allTurns: turns, jumpingTo: 999) == 5)
    }

    // MARK: Items

    @Test func onlyWebLinksOpen() {
        #expect(Self.item("a", at: 1, url: "https://sheprd.org").link != nil)
        for url in ["javascript:alert(1)", "sheprd://file/x", "file:///etc/passwd", "https://", ""] {
            #expect(Self.item("a", at: 1, url: url).link == nil)
        }
    }

    @Test func fileNamesAreSafeAndKeepTheirType() {
        var item = Self.item("a", at: 1)
        item.name = "../../etc/passwd"
        #expect(!item.filename.contains("/"))
        #expect(!item.filename.hasPrefix("."))
        item.name = "Sheprd-iOS.ipa"
        #expect(item.filename == "Sheprd-iOS.ipa")
        #expect(item.badge == "IPA")
        item.name = nil
        item.title = "Variant A: glass"
        item.mime = "image/png"
        #expect(item.filename == "Variant A- glass.png")
        #expect(item.badge == nil)
    }

    @Test func aQuerySendsOnlyWhatItFilters() {
        #expect(LibraryQuery().parameters(after: nil, limit: 60) == ["limit": "60"])
        let query = LibraryQuery(kind: .mockup, author: .user, host: "h", repository: "sheprd", words: " glass pill ")
        #expect(query.parameters(after: LibraryPlace(at: 5, id: "x"), limit: 10) == [
            "limit": "10", "kind": "mockup", "author": "user", "host": "h", "repository": "sheprd",
            "q": "glass pill", "before": "5", "before_id": "x",
        ])
        let long = LibraryQuery(words: String(repeating: "é", count: 900)).parameters(after: nil, limit: 1)
        #expect((long["q"]?.utf8.count ?? 0) <= 512)
        #expect(LibraryQuery(kind: .link).isKept)
        #expect(!query.isKept)
    }

    @Test func aCheckoutsRepositoryIsNamedAsTheLibraryNamesIt() {
        #expect(LibraryQuery.repository(gitDirectory: "/Users/demo/forecast/.git") == "forecast")
        #expect(LibraryQuery.repository(gitDirectory: "/srv/git/forecast.git") == "forecast")
        #expect(LibraryQuery.repository(gitDirectory: "") == nil)
    }

    // MARK: Merging

    @Test func aPageOfKindsItCannotShowStillLeadsToTheNext() throws {
        let newer = Data("""
        {"items": [{"id": "00000000-0000-0000-0000-00000000000B", "kind": "hologram", "author": "agent", "at": 9,
                    "host": {"id": "h", "label": "studio"}}], "more": true}
        """.utf8)
        var merge = LibraryMerge()
        merge.show(try JSONDecoder().decode(LibraryListing.self, from: newer), from: "one", live: true)
        #expect(merge.entries.isEmpty)
        let next = try #require(merge.next)
        merge.append(Self.page([Self.item("a", at: 1)]), from: "one", after: next.after)
        #expect(Self.ids(merge) == ["a"])
    }

    @Test func anItemTwoComputersListShowsOnce() {
        var merge = LibraryMerge()
        merge.show(Self.page([Self.item("b", at: 2), Self.item("a", at: 1)]), from: "one", live: true)
        merge.show(Self.page([Self.item("c", at: 3), Self.item("b", at: 2, kept: false, version: 1)]), from: "two", live: true)
        #expect(Self.ids(merge) == ["c", "b", "a"])
        #expect(merge.entries[1].sources == ["one", "two"])
        // One of them heard of the purge.
        #expect(!merge.entries[1].item.kept)
    }

    @Test func anItemSentAgainAfterAPurgeIsKeptThoughOneComputerLags() {
        var merge = LibraryMerge()
        merge.show(Self.page([Self.item("a", at: 1, kept: false, version: 2)]), from: "one", live: true)
        merge.show(Self.page([Self.item("a", at: 9, version: 3)]), from: "two", live: true)
        #expect(merge.entries.count == 1)
        #expect(merge.entries[0].item.kept)
        #expect(merge.entries[0].item.at == 9)
        #expect(merge.entries[0].sources == ["one", "two"])
    }

    @Test func itemsSentAtOnceSortByIdAsTheComputersDo() {
        var merge = LibraryMerge()
        merge.show(Self.page([Self.item("a", at: 1)]), from: "one", live: true)
        merge.show(Self.page([Self.item("b", at: 1)]), from: "two", live: true)
        #expect(Self.ids(merge) == ["b", "a"])
    }

    @Test func aLinkSentInSeveralChatsShowsItsNewest() {
        var merge = LibraryMerge()
        merge.show(Self.page([Self.item("a", at: 1, kind: .link, url: "https://x.org")]), from: "one", live: true)
        merge.show(Self.page([Self.item("b", at: 2, kind: .link, url: "https://x.org")]), from: "two", live: true)
        #expect(Self.ids(merge) == ["b"])
    }

    @Test func nothingShowsThatANextPageCouldComeAbove() {
        var merge = LibraryMerge()
        merge.show(Self.page([Self.item("z", at: 100), Self.item("y", at: 90)], more: true), from: "busy", live: true)
        merge.show(Self.page([Self.item("x", at: 95), Self.item("b", at: 20), Self.item("a", at: 10)]), from: "quiet", live: true)
        #expect(Self.ids(merge) == ["z", "x", "y"])
        #expect(merge.next?.device == "busy")
        #expect(merge.next?.after == LibraryPlace(at: 90, id: "y"))

        let before = Self.ids(merge)
        merge.append(Self.page([Self.item("w", at: 50), Self.item("v", at: 15)], more: true), from: "busy", after: LibraryPlace(at: 90, id: "y"))
        #expect(Self.ids(merge) == ["z", "x", "y", "w", "b", "v"])
        #expect(Array(Self.ids(merge).prefix(before.count)) == before)

        merge.append(Self.page([Self.item("u", at: 5)]), from: "busy", after: LibraryPlace(at: 15, id: "v"))
        #expect(Self.ids(merge) == ["z", "x", "y", "w", "b", "v", "a", "u"])
        #expect(merge.next == nil)
    }

    @Test func theComputerHoldingBackTheRestIsPagedFirst() {
        var merge = LibraryMerge()
        merge.show(Self.page([Self.item("a", at: 10)], more: true), from: "one", live: true)
        merge.show(Self.page([Self.item("b", at: 40)], more: true), from: "two", live: true)
        #expect(merge.next?.device == "two")
    }

    @Test func aComputerThatWentAwayHoldsNothingBack() {
        var merge = LibraryMerge()
        merge.show(Self.page([Self.item("z", at: 100)], more: true), from: "away", live: false)
        merge.show(Self.page([Self.item("a", at: 10)]), from: "here", live: true)
        #expect(Self.ids(merge) == ["z", "a"])
        #expect(merge.next == nil)

        merge.show(Self.page([Self.item("z", at: 100)], more: true), from: "away", live: true)
        #expect(Self.ids(merge) == ["z"])
        merge.pause("away")
        #expect(Self.ids(merge) == ["z", "a"])
    }

    @Test func aFresherFirstPageKeepsTheOlderOnesItReaches() {
        var merge = LibraryMerge()
        merge.show(Self.page([Self.item("c", at: 3), Self.item("b", at: 2)], more: true), from: "one", live: true)
        merge.append(Self.page([Self.item("a", at: 1)]), from: "one", after: LibraryPlace(at: 2, id: "b"))
        merge.show(Self.page([Self.item("d", at: 4), Self.item("c", at: 3)], more: true), from: "one", live: true)
        #expect(Self.ids(merge) == ["d", "c", "b", "a"])
        #expect(merge.next == nil)
        // One that does not reach them starts over, as a gap may lie between.
        merge.show(Self.page([Self.item("z", at: 99)], more: true), from: "one", live: true)
        #expect(Self.ids(merge) == ["z"])
        // A page asked for before that would leave the gap unseen.
        let late = merge.append(Self.page([Self.item("a", at: 1)]), from: "one", after: LibraryPlace(at: 2, id: "b"))
        #expect(!late)
        #expect(Self.ids(merge) == ["z"])
    }

    @Test func aPageThatDoesNotMoveOnEndsTheList() {
        var merge = LibraryMerge()
        let page = Self.page([Self.item("a", at: 1)], more: true)
        merge.show(page, from: "one", live: true)
        merge.append(page, from: "one", after: LibraryPlace(at: 1, id: "a"))
        #expect(merge.next == nil)
    }

    @Test func countsShowOnlyWhenTheComputersKnowTheSameOnes() {
        var merge = LibraryMerge()
        #expect(merge.counts == nil)
        merge.show(Self.page([], hosts: ["a", "b"], media: 7), from: "one", live: true)
        merge.show(Self.page([], hosts: ["b", "a"], media: 9), from: "two", live: true)
        // A computer with an empty library changes nothing.
        merge.show(Self.page([], hosts: []), from: "new", live: true)
        #expect(merge.counts?.media == 9)
        merge.show(Self.page([], hosts: ["c"], media: 2), from: "three", live: true)
        #expect(merge.counts == nil)
    }

    @Test func forgottenComputersLeave() {
        var merge = LibraryMerge()
        merge.show(Self.page([Self.item("a", at: 1)]), from: "one", live: true)
        merge.show(Self.page([Self.item("b", at: 2)]), from: "two", live: true)
        merge.keep(only: ["two"])
        #expect(Self.ids(merge) == ["b"])
        merge.drop("two")
        #expect(merge.entries.isEmpty)
    }

    // MARK: Owners

    @Test func aComputersOwnItemsNameIt() {
        var merge = LibraryMerge()
        merge.show(Self.page([Self.item("a", at: 1, host: "x")], hosts: ["x"]), from: "one", live: true)
        merge.show(Self.page([Self.item("b", at: 2, host: "y")], hosts: ["x", "y"]), from: "two", live: true)
        // A guess, as neither said which host it is.
        #expect(merge.entries.map(\.owner) == [nil, nil])
        #expect(merge.entries.map(\.likelyOwner) == [nil, "one"])
    }

    @Test func aPageMaySayWhichComputerAnswered() throws {
        let decode = { (here: String) in
            try JSONDecoder().decode(LibraryListing.self, from: Data(#"{"items": []\#(here)}"#.utf8)).here
        }
        #expect(try decode(#", "here": {"id": "x", "label": "studio"}"#) == LibraryHost(id: "x", label: "studio"))
        for nothing in ["", #", "here": null"#, #", "here": 4"#, #", "here": {"id": "", "label": ""}"#] {
            #expect(try decode(nothing) == nil)
        }
    }

    @Test func aRenamedComputerIsStillTheOneItSaysItIs() throws {
        var merge = LibraryMerge()
        let renamed = LibraryHost(id: "x", label: "new-name")
        merge.show(Self.page([Self.item("a", at: 1, host: "x")], hosts: ["x", "y"], here: renamed), from: "one", live: true)
        // Another computer now goes by the name the item was sent under.
        let computers = [(device: "one", name: "new-name"), (device: "two", name: "x")]
        let entry = try #require(merge.entries.first)
        #expect(entry.owner == "one")
        #expect(LibraryOwner.device(of: entry, among: computers) == "one")
        // A later page that does not say keeps what it said.
        merge.show(Self.page([Self.item("a", at: 1, host: "x")], hosts: ["x", "y"]), from: "one", live: true)
        #expect(merge.entries.first?.owner == "one")
    }

    @Test func twoComputersOfOneNameAreToldApart() {
        let item = { (id: String, at: Int64, host: String) in
            LibrarySentItem(id: id, kind: .media, at: at, host: LibraryHost(id: host, label: "mac-mini"))
        }
        let items = [item("c", 3, "z"), item("b", 2, "y"), item("a", 1, "x")]
        let computers = [(device: "one", name: "mac-mini"), (device: "two", name: "mac-mini")]
        var merge = LibraryMerge()
        merge.show(Self.page(items, hosts: ["x", "y", "z"], here: LibraryHost(id: "x", label: "mac-mini")), from: "one", live: true)
        // The other did not say yet, so what is not the first's may be its.
        #expect(merge.entries.map { LibraryOwner.device(of: $0, among: computers) } == ["two", "two", "one"])
        merge.show(Self.page(items, hosts: ["x", "y", "z"], here: LibraryHost(id: "y", label: "mac-mini")), from: "two", live: true)
        // A third of that name, not paired, is neither of them.
        #expect(merge.entries.map { LibraryOwner.device(of: $0, among: computers) } == [nil, "two", "one"])
    }

    @Test func hostNamesMatchComputerNames() {
        let computers = [(device: "1", name: "Dev’s MacBook Pro"), (device: "2", name: "studio"), (device: "3", name: "twin"), (device: "4", name: "Twin")]
        #expect(LibraryOwner.device(of: LibraryHost(id: "h", label: "Devs-MacBook-Pro.local"), among: computers) == "1")
        #expect(LibraryOwner.device(of: LibraryHost(id: "h", label: "studio"), among: computers) == "2")
        #expect(LibraryOwner.device(of: LibraryHost(id: "h", label: "twin"), among: computers) == nil)
        #expect(LibraryOwner.device(of: LibraryHost(id: "h", label: "elsewhere"), among: computers) == nil)
    }

    // MARK: Days

    @Test func entriesGroupByDay() throws {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = try #require(TimeZone(identifier: "UTC"))
        let now = try #require(calendar.date(from: DateComponents(year: 2026, month: 12, day: 9, hour: 12)))
        let entries = [1.0, 5, 20, 24 * 2, 24 * 400].enumerated().map { index, hours in
            let at = Int64(now.addingTimeInterval(-hours * 3600).timeIntervalSince1970 * 1000)
            return LibraryEntry(item: Self.item("\(index)", at: at), sources: ["one"])
        }
        let days = LibraryDay.group(entries, calendar: calendar)
        #expect(days.map(\.entries.count) == [2, 1, 1, 1])
        let titles = days.map { $0.title(now: now, calendar: calendar, locale: Locale(identifier: "en_GB")) }
        #expect(titles[0] == "Today")
        #expect(titles[1] == "Yesterday")
        #expect(titles[2].contains("Monday") && titles[2].contains("December") && !titles[2].contains("2026"))
        #expect(titles[3].contains("2025"))
    }

    @Test func aPurgeAgeCountsBackFromNow() {
        let now = Date(timeIntervalSince1970: 100 * 86_400)
        #expect(LibraryPurgeAge.month.before(now) == 70 * 86_400_000)
    }

    // MARK: Demo

    @Test func theDemoFillsEveryKindAndPages() {
        for kind in LibraryKind.allCases {
            let listing = DemoData.library(LibraryQuery(kind: kind))
            #expect(!listing.items.isEmpty)
            #expect(listing.items.count == listing.counts[kind])
        }
        let first = DemoData.library(LibraryQuery(), limit: 4)
        let second = DemoData.library(LibraryQuery(), after: first.end, limit: 60)
        #expect(first.more)
        #expect(first.items.count + second.items.count == first.counts.media + first.counts.mockup + first.counts.file + first.counts.link)
        #expect(Set(first.items.map(\.id)).isDisjoint(with: second.items.map(\.id)))
        #expect(DemoData.library(LibraryQuery(words: "landing hero")).items.count == 1)
    }
}
