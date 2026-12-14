//! Random branch names for new worktrees and the shared stem of a fan-out.

use std::hash::{BuildHasher, RandomState};

pub(crate) fn branch_seed() -> u64 {
    getrandom::u64().unwrap_or_else(|_| RandomState::new().hash_one(std::time::SystemTime::now()))
}

pub(crate) fn proposed_branch() -> String {
    generated_branch_slug(branch_seed())
}

/// Keep in sync with BranchProposal.swift and BranchProposal.kt. Each word
/// gets seven independent bits above the four hex digits of the suffix.
pub(crate) fn generated_branch_slug(seed: u64) -> String {
    const ADJECTIVES: [&str; 128] = [
        "able", "agile", "airy", "alpine", "amber", "ancient", "arctic", "autumn", "azure",
        "balanced", "blue", "bold", "brave", "breezy", "bright", "brisk", "bronze", "calm",
        "candid", "chilly", "clean", "clear", "clever", "cloudy", "cool", "copper", "cosmic",
        "cozy", "crisp", "crystal", "curious", "cyan", "daring", "deep", "distant", "eager",
        "early", "easy", "emerald", "even", "fair", "fast", "fiery", "fine", "fleet", "floral",
        "flying", "foggy", "fresh", "frosty", "gentle", "giant", "glacial", "golden", "grand",
        "green", "happy", "hazy", "hidden", "high", "hollow", "humble", "icy", "indigo", "jade",
        "jolly", "keen", "kind", "lazy", "lemon", "lively", "lofty", "lone", "loud", "lucky",
        "lunar", "mellow", "merry", "mild", "misty", "modern", "mossy", "navy", "neat", "nimble",
        "noble", "northern", "open", "orange", "pale", "peaceful", "pink", "playful", "polar",
        "proud", "purple", "quick", "quiet", "radiant", "rapid", "rare", "red", "rich", "rosy",
        "round", "royal", "ruby", "sandy", "sharp", "shiny", "silent", "silver", "smooth", "snowy",
        "soft", "solar", "solid", "steady", "still", "sunny", "swift", "tall", "teal", "tidy",
        "vivid", "warm", "wild", "wise",
    ];
    const NOUNS: [&str; 128] = [
        "acorn", "arch", "aspen", "atlas", "aurora", "badger", "bay", "beach", "bear", "bee",
        "birch", "bison", "bloom", "bluff", "breeze", "brook", "canyon", "cascade", "cave",
        "cedar", "cliff", "cloud", "coast", "comet", "coral", "cove", "crane", "creek", "crest",
        "dawn", "deer", "delta", "dune", "eagle", "elm", "ember", "falcon", "fern", "field",
        "finch", "fjord", "flame", "forest", "fox", "frost", "garden", "glacier", "grove", "gull",
        "harbor", "hare", "hawk", "haze", "heron", "hill", "horizon", "island", "lagoon", "lake",
        "lark", "leaf", "light", "lotus", "lynx", "maple", "marsh", "meadow", "mesa", "mist",
        "moon", "moss", "mountain", "oak", "ocean", "orbit", "orchid", "otter", "owl", "panda",
        "path", "peach", "peak", "pearl", "pebble", "pine", "planet", "plume", "pond", "prairie",
        "quartz", "rain", "raven", "reef", "ridge", "river", "robin", "rock", "rose", "sail",
        "seal", "shell", "shore", "sky", "slope", "snow", "sparrow", "spring", "spruce", "star",
        "stone", "stream", "summit", "sun", "swan", "tide", "tiger", "trail", "tree", "trout",
        "tundra", "valley", "wave", "willow", "wind", "wolf", "wood", "wren", "zebra",
    ];
    let adjective = ADJECTIVES[((seed >> 16) & 127) as usize];
    let noun = NOUNS[((seed >> 23) & 127) as usize];
    let suffix = seed & 0xffff;
    format!(
        "{}/{adjective}-{noun}-{suffix:04x}",
        crate::worktree::PREFIX
    )
}

#[cfg(test)]
mod tests {
    use crate::worktree::{generated_branch_slug, proposed_branch};

    #[test]
    fn generated_branches_are_namespaced_and_reproducible() {
        assert_eq!(generated_branch_slug(0), "worktree/able-acorn-0000");
        assert_eq!(
            generated_branch_slug(0x0081_0009),
            "worktree/agile-arch-0009"
        );
        assert_eq!(generated_branch_slug(u64::MAX), "worktree/wise-zebra-ffff");
        let proposed = proposed_branch();
        assert!(proposed.starts_with("worktree/"), "{proposed}");
        assert_eq!(proposed.split('-').count(), 3, "{proposed}");
    }

    #[test]
    fn every_word_pair_is_distinct_with_a_fixed_suffix() {
        let mut branches = std::collections::HashSet::new();
        for pair in 0..128 * 128 {
            let branch = generated_branch_slug((pair << 16) | 0xcafe);
            assert!(branch.ends_with("-cafe"));
            assert!(branches.insert(branch));
        }
    }
}
