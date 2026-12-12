use super::*;

fn release(tag: &str, beta: bool, body: &str) -> serde_json::Value {
    serde_json::json!({
        "tag_name": tag, "draft": false, "prerelease": beta, "body": body,
        "published_at": "2026-12-11T18:05:01Z", "assets": []
    })
}

/// Reads `pages` as GitHub lists them, then nothing.
fn read(channel: UpdateChannel, pages: &[Vec<serde_json::Value>]) -> Result<Vec<ReleaseChanges>> {
    let mut pages = pages.iter();
    collect(channel, |_, _| {
        serde_json::to_vec(pages.next().unwrap_or(&Vec::new())).map_err(Error::ReleaseJson)
    })
}

fn texts(release: &ReleaseChanges) -> Vec<&str> {
    release
        .changes
        .iter()
        .map(|change| change.text.as_str())
        .collect()
}

#[test]
fn recent_combines_the_betas_once_under_the_newest_build() -> Result<()> {
    // As published: each beta repeats everything since the last stable.
    let listing = vec![
        release("v20261211.99", true, "### Added\n- One\n- Two\n"),
        release(
            "v20261211.131",
            true,
            "### Added\n- One\n- Two\n- Three\n\n### Fixed\n- Four\n",
        ),
        release("v20261211.130", true, "### Added\n- One\n- Two\n"),
        release("v20261210.1", false, "### Added\n- Zero\n"),
    ];
    let listed = read(UpdateChannel::Beta, &[listing])?;
    let versions: Vec<_> = listed.iter().map(|release| &*release.version).collect();
    assert_eq!(versions, ["20261211.131", "20261210.1"]);
    assert_eq!(texts(&listed[0]), ["One", "Two", "Three", "Four"]);
    assert_eq!(listed[0].changes[3].kind, ChangeKind::Fixed);
    assert_eq!(listed[0].published, Some(1_797_012_301));
    assert!(listed[0].beta);
    assert_eq!(texts(&listed[1]), ["Zero"]);
    Ok(())
}

#[test]
fn promotion_resets_recent_even_when_newer_notes_still_include_the_promotion() -> Result<()> {
    let mut listing = vec![
        release("v20261211.99", true, "### Added\n- Superseded"),
        release("v20261211.102", true, "### Fixed\n- Two"),
        release("v20261211.101", true, "### Added\n- Promoted\n- One"),
        release("v20261211.100", false, "### Added\n- Promoted"),
        release("v20261210.1", false, "### Fixed\n- Old"),
    ];
    let listed = read(UpdateChannel::Beta, &[listing.clone()])?;
    assert_eq!(listed.len(), 2);
    assert_eq!(texts(&listed[0]), ["One", "Two"]);
    assert_eq!(listed[1].version, "20261211.100");
    assert_eq!(texts(&listed[1]), ["Promoted"]);

    listing[1]["prerelease"] = false.into();
    listing[1]["body"] = "### Added\n- One\n### Fixed\n- Two".into();
    let listed = read(UpdateChannel::Beta, &[listing])?;
    assert_eq!(listed.len(), 1);
    assert!(!listed[0].beta);
    assert_eq!(texts(&listed[0]), ["One", "Two"]);
    Ok(())
}

#[test]
fn the_stable_channel_only_reads_the_latest_production_notes() -> Result<()> {
    let listed = collect(UpdateChannel::Stable, |url, limit| {
        assert_eq!((url, limit), (LATEST_URL, METADATA_LIMIT));
        serde_json::to_vec(&release("v20261211.2", false, "### Fixed\n- One\n- Two\n"))
            .map_err(Error::ReleaseJson)
    })?;
    assert_eq!(listed.len(), 1);
    assert_eq!(texts(&listed[0]), ["One", "Two"]);
    Ok(())
}

#[test]
fn production_is_still_listed_after_more_betas_than_the_page_budget() -> Result<()> {
    let mut pages = 0;
    let listed = collect(UpdateChannel::Beta, |url, _| {
        if url == LATEST_URL {
            return serde_json::to_vec(&release("v20261210.1", false, "### Added\n- Stable"))
                .map_err(Error::ReleaseJson);
        }
        pages += 1;
        let listing: Vec<_> = (1..=20)
            .map(|run| {
                let tag = format!("v20261211.{}", pages * 20 + run);
                release(&tag, true, "### Added\n- Beta")
            })
            .collect();
        serde_json::to_vec(&listing).map_err(Error::ReleaseJson)
    })?;
    assert_eq!(pages, HISTORY_MAX_PAGES);
    assert_eq!(listed.len(), 2);
    assert_eq!(texts(&listed[0]), ["Beta"]);
    assert_eq!(texts(&listed[1]), ["Stable"]);
    Ok(())
}

#[test]
fn only_this_apps_changes_are_listed() -> Result<()> {
    let body = "GUI-only release.\n- Not a change\n\n### Added\n- [chat] In the app (#12)\n\
                - [android] On a phone\n- **BREAKING:** [cli] Gone (soon)\n\n\
                ### Documentation\n- A page\n\n## [android-v1]\n- Loose\n";
    let listed = read(
        UpdateChannel::Beta,
        &[vec![release("v20261210.1", true, body)]],
    )?;
    assert_eq!(texts(&listed[0]), ["In the app", "BREAKING: Gone (soon)"]);
    Ok(())
}

#[test]
fn paging_passes_android_releases_and_stops_once_a_day_is_whole() -> Result<()> {
    let android = vec![release("android-v20261211.602", true, "### Added\n- Phone\n"); 20];
    let day = |day: u32, runs: std::ops::RangeInclusive<u32>| -> Vec<_> {
        runs.map(|run| release(&format!("v{day}.{run}"), true, "### Added\n- Same\n"))
            .collect()
    };
    // As GitHub lists them: same-day tags as text, so `.99` before `.131`.
    let mut first = day(20261211, 90..=99);
    first.extend(day(20261211, 100..=109));
    let pages = [
        android,
        first,
        vec![
            release("v20261211.130", false, "### Fixed\n- Previous"),
            release("v20261211.131", true, "### Added\n- Same"),
        ],
        day(20261210, 1..=20),
    ];
    let mut asked = 0;
    let listed = collect(UpdateChannel::Beta, |_, _| {
        asked += 1;
        serde_json::to_vec(pages.get(asked - 1).unwrap_or(&Vec::new())).map_err(Error::ReleaseJson)
    })?;
    // The stable tag and .131 are on the next page. The fourth page
    // reaches an earlier day so the whole stable day is known.
    assert_eq!(asked, 4);
    assert_eq!(listed[0].version, "20261211.131");
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[1].version, "20261211.130");
    Ok(())
}

#[test]
fn a_failed_page_keeps_the_earlier_ones_but_a_failed_first_page_fails() -> Result<()> {
    let mut asked = 0;
    let listed = collect(UpdateChannel::Beta, |_, _| {
        asked += 1;
        match asked {
            1 => serde_json::to_vec(&[release("v20261211.1", false, "### Added\n- One\n")])
                .map_err(Error::ReleaseJson),
            _ => Err(Error::HttpStatus(503)),
        }
    })?;
    assert_eq!(listed.len(), 1);
    assert!(matches!(
        collect(UpdateChannel::Beta, |_, _| Err(Error::HttpStatus(503))),
        Err(Error::HttpStatus(503))
    ));
    Ok(())
}

#[test]
fn long_releases_are_bounded_and_say_so() -> Result<()> {
    let mut body = String::from("### Added\n");
    for index in 0..MAX_CHANGES + 5 {
        body.push_str(&format!("- {index} {}\n", "x".repeat(500)));
    }
    let listed = read(
        UpdateChannel::Beta,
        &[vec![
            release("v20261211.2", true, &body),
            release("v20261211.1", true, &body),
        ]],
    )?;
    assert_eq!(listed[0].changes.len(), MAX_CHANGES);
    assert_eq!(listed[0].omitted, 5);
    assert_eq!(listed[0].changes[0].text.chars().count(), MAX_CHARS);
    Ok(())
}

#[test]
fn versions_compare_by_number_and_a_local_build_is_never_newer() {
    assert!(is_newer("20261211.131", "20261211.99"));
    assert!(!is_newer("20261211.99", "20261211.99"));
    assert!(!is_newer("dev", "20261211.99"));
    assert!(!is_newer("20261211.99", "dev"));
}
