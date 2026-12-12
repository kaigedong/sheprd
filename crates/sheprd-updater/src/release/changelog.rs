//! App Updates shows the latest stable release and, on the beta channel,
//! one entry for everything since it. Beta notes are cumulative
//! (`scripts/release/generate-changelog.sh`) and promotion keeps the tag.
//!
//! Notes come from GitHub and no signature covers them, so they are text to
//! show and nothing more.

use super::{
    Error, HISTORY_LIMIT, HISTORY_MAX_PAGES, HISTORY_URL, LATEST_URL, METADATA_LIMIT, Release,
    RequestProfile, Result, UpdateChannel, page_url, parse_history, parse_release, read_bounded,
    repository, request_exact,
};
use std::{collections::HashSet, sync::atomic::AtomicBool};

/// The most changes one release lists. A stable release can fold in months.
const MAX_CHANGES: usize = 200;
/// The longest change shown; commit subjects are far shorter.
const MAX_CHARS: usize = 300;
/// Commit scopes of what is not this app: the phone apps, the site, and the
/// release tooling.
const ELSEWHERE: &[&str] = &[
    // keep-sorted start
    "android", "ci", "docs", "ios", "mobile", "release", "runners", "site",
    "website",
    // keep-sorted end
];

/// The section of the notes a change is listed under, in the order shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ChangeKind {
    Added,
    Changed,
    Fixed,
    Security,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub kind: ChangeKind,
    pub text: String,
}

/// The stable release or the combined changes through the newest beta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseChanges {
    /// The calendar version, without `v`.
    pub version: String,
    pub beta: bool,
    /// When GitHub published it, in Unix seconds.
    pub published: Option<i64>,
    pub changes: Vec<Change>,
    /// Changes past the most one release lists.
    pub omitted: usize,
}

/// Whether `version` names a published build, not a local one.
pub fn is_release(version: &str) -> bool {
    super::parse_version(version).is_some()
}

/// Whether `version` is a later release than `other`; never for a local
/// build, which has no calendar version.
pub fn is_newer(version: &str, other: &str) -> bool {
    super::parse_version(version)
        .zip(super::parse_version(other))
        .is_some_and(|(version, other)| version > other)
}

/// The newest releases of `channel`, newest first. Blocking: run it on a
/// worker thread.
pub fn release_changes(channel: UpdateChannel, cancel: &AtomicBool) -> Result<Vec<ReleaseChanges>> {
    collect(channel, |url, limit| {
        repository::fetch(url, |url| {
            read_bounded(
                request_exact(url, RequestProfile::Metadata, cancel)?
                    .into_body()
                    .into_reader(),
                limit,
                cancel,
            )
        })
    })
}

/// Injects only the transport, so tests run the real paging and comparison.
fn collect(
    channel: UpdateChannel,
    mut fetch: impl FnMut(&str, usize) -> Result<Vec<u8>>,
) -> Result<Vec<ReleaseChanges>> {
    let mut known = HashSet::new();
    if channel == UpdateChannel::Stable {
        let stable = parse_release(&fetch(LATEST_URL, METADATA_LIMIT)?)?;
        return Ok(vec![changes(stable, [], &mut known)]);
    }

    let mut betas = Vec::new();
    let mut stable = None;
    for page in 1..=HISTORY_MAX_PAGES {
        let listing = match fetch(&page_url(HISTORY_URL, page), HISTORY_LIMIT)
            .and_then(|bytes| parse_history(&bytes))
        {
            Ok(listing) => listing,
            Err(_) if stable.is_some() || !betas.is_empty() => break,
            Err(error) => return Err(error),
        };
        if listing.is_empty() {
            break;
        }
        // GitHub sorts same-day tags as text (.99 before .131). Finish the
        // stable release's day before deciding which betas came after it.
        let mut earliest_day = u64::MAX;
        for mut release in listing {
            let Some(version) = release.published() else {
                continue;
            };
            earliest_day = earliest_day.min(version.0);
            release.assets = Vec::new();
            if release.prerelease {
                betas.push((version, release));
            } else if stable.as_ref().is_none_or(|(latest, _)| version > *latest) {
                stable = Some((version, release));
            }
        }
        if stable
            .as_ref()
            .is_some_and(|((day, _), _)| earliest_day < *day)
        {
            break;
        }
    }
    // Frequent automatic builds can push production beyond the page limit.
    // Keep the cumulative beta notes even if the separate lookup fails.
    if stable.is_none()
        && let Ok(release) =
            fetch(LATEST_URL, METADATA_LIMIT).and_then(|bytes| parse_release(&bytes))
        && let Some(version) = super::parse_version(&release.version)
    {
        stable = Some((version, release));
    }
    let mut listed = Vec::with_capacity(2);
    // A beta built before promotion may still repeat the promoted changes.
    if let Some((version, release)) = stable {
        betas.retain(|(beta, _)| *beta > version);
        listed.push(changes(release, [], &mut known));
    }
    betas.sort_by_key(|(version, _)| std::cmp::Reverse(*version));
    let mut betas = betas.into_iter().map(|(_, release)| release);
    if let Some(newest) = betas.next() {
        listed.insert(0, changes(newest, betas, &mut known));
    }
    if listed.is_empty() {
        return Err(Error::NoPublishedRelease);
    }
    Ok(listed)
}

/// Use the newest build's identity for the link and date. Count and cap
/// changes only after combining all the notes in the section.
fn changes(
    release: Release,
    earlier: impl IntoIterator<Item = Release>,
    known: &mut HashSet<String>,
) -> ReleaseChanges {
    let mut changes = Vec::new();
    for notes in std::iter::once(release.body)
        .chain(earlier.into_iter().map(|r| r.body))
        .flatten()
    {
        append_changes(&notes, known, &mut changes);
    }
    // Notes that fold in several tags repeat each heading.
    changes.sort_by_key(|change| change.kind);
    let omitted = changes.len().saturating_sub(MAX_CHANGES);
    changes.truncate(MAX_CHANGES);
    ReleaseChanges {
        version: release.version.trim_start_matches('v').to_owned(),
        beta: release.prerelease,
        published: release
            .published_at
            .and_then(|at| chrono::DateTime::parse_from_rfc3339(&at).ok())
            .map(|at| at.timestamp()),
        changes,
        omitted,
    }
}

fn append_changes(body: &str, known: &mut HashSet<String>, changes: &mut Vec<Change>) {
    let mut kind = None;
    for line in body.lines() {
        if let Some(heading) = line.strip_prefix('#') {
            kind = match heading.trim_start_matches('#').trim() {
                "Added" => Some(ChangeKind::Added),
                "Changed" => Some(ChangeKind::Changed),
                "Fixed" => Some(ChangeKind::Fixed),
                "Security" => Some(ChangeKind::Security),
                _ => None,
            };
            continue;
        }
        let Some((kind, line)) = kind.zip(line.strip_prefix("- ")) else {
            continue;
        };
        if !known.insert(line.trim().to_owned()) {
            continue;
        }
        let Some(text) = in_this_app(line) else {
            continue;
        };
        changes.push(Change { kind, text });
    }
}

/// A change's words without its `[scope]` and pull request number, or `None`
/// when its scope is not this app.
fn in_this_app(line: &str) -> Option<String> {
    let (breaking, line) = match line.trim().strip_prefix("**BREAKING:** ") {
        Some(rest) => ("BREAKING: ", rest),
        None => ("", line.trim()),
    };
    let text = match line
        .strip_prefix('[')
        .and_then(|rest| rest.split_once("] "))
    {
        Some((scope, _)) if ELSEWHERE.contains(&scope) => return None,
        Some((_, text)) => text,
        None => line,
    };
    let text = text
        .rsplit_once(" (#")
        .filter(|(_, number)| {
            number
                .strip_suffix(')')
                .is_some_and(|number| number.bytes().all(|byte| byte.is_ascii_digit()))
        })
        .map_or(text, |(text, _)| text);
    (!text.is_empty()).then(|| {
        breaking
            .chars()
            .chain(text.chars())
            .filter(|character| !character.is_control())
            .take(MAX_CHARS)
            .collect()
    })
}

#[cfg(test)]
mod tests;
