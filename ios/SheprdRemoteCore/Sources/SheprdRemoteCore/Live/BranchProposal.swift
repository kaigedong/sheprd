// Compiled into both SheprdRemoteCore and the macOS Share extension.
enum BranchProposal {
    private static let adjectives = [
        "able", "agile", "airy", "alpine", "amber", "ancient", "arctic", "autumn",
        "azure", "balanced", "blue", "bold", "brave", "breezy", "bright", "brisk",
        "bronze", "calm", "candid", "chilly", "clean", "clear", "clever", "cloudy",
        "cool", "copper", "cosmic", "cozy", "crisp", "crystal", "curious", "cyan",
        "daring", "deep", "distant", "eager", "early", "easy", "emerald", "even",
        "fair", "fast", "fiery", "fine", "fleet", "floral", "flying", "foggy",
        "fresh", "frosty", "gentle", "giant", "glacial", "golden", "grand", "green",
        "happy", "hazy", "hidden", "high", "hollow", "humble", "icy", "indigo",
        "jade", "jolly", "keen", "kind", "lazy", "lemon", "lively", "lofty",
        "lone", "loud", "lucky", "lunar", "mellow", "merry", "mild", "misty",
        "modern", "mossy", "navy", "neat", "nimble", "noble", "northern", "open",
        "orange", "pale", "peaceful", "pink", "playful", "polar", "proud", "purple",
        "quick", "quiet", "radiant", "rapid", "rare", "red", "rich", "rosy",
        "round", "royal", "ruby", "sandy", "sharp", "shiny", "silent", "silver",
        "smooth", "snowy", "soft", "solar", "solid", "steady", "still", "sunny",
        "swift", "tall", "teal", "tidy", "vivid", "warm", "wild", "wise",
    ]
    private static let nouns = [
        "acorn", "arch", "aspen", "atlas", "aurora", "badger", "bay", "beach",
        "bear", "bee", "birch", "bison", "bloom", "bluff", "breeze", "brook",
        "canyon", "cascade", "cave", "cedar", "cliff", "cloud", "coast", "comet",
        "coral", "cove", "crane", "creek", "crest", "dawn", "deer", "delta",
        "dune", "eagle", "elm", "ember", "falcon", "fern", "field", "finch",
        "fjord", "flame", "forest", "fox", "frost", "garden", "glacier", "grove",
        "gull", "harbor", "hare", "hawk", "haze", "heron", "hill", "horizon",
        "island", "lagoon", "lake", "lark", "leaf", "light", "lotus", "lynx",
        "maple", "marsh", "meadow", "mesa", "mist", "moon", "moss", "mountain",
        "oak", "ocean", "orbit", "orchid", "otter", "owl", "panda", "path",
        "peach", "peak", "pearl", "pebble", "pine", "planet", "plume", "pond",
        "prairie", "quartz", "rain", "raven", "reef", "ridge", "river", "robin",
        "rock", "rose", "sail", "seal", "shell", "shore", "sky", "slope",
        "snow", "sparrow", "spring", "spruce", "star", "stone", "stream", "summit",
        "sun", "swan", "tide", "tiger", "trail", "tree", "trout", "tundra",
        "valley", "wave", "willow", "wind", "wolf", "wood", "wren", "zebra",
    ]

    // Match worktree/proposal.rs and BranchProposal.kt. Keep the low 16 bits for the suffix.
    static func generate(seed: UInt64 = .random(in: .min ... .max)) -> String {
        let adjective = adjectives[Int((seed >> 16) & 127)]
        let noun = nouns[Int((seed >> 23) & 127)]
        let suffix = String(seed & 0xffff, radix: 16)
        return "worktree/\(adjective)-\(noun)-\(String(repeating: "0", count: 4 - suffix.count))\(suffix)"
    }
}
