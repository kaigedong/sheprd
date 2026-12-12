use super::*;

fn release(tag: &str, prerelease: bool) -> serde_json::Value {
    serde_json::json!({"tag_name": tag, "draft": false, "prerelease": prerelease, "assets": [{
        "name": "update-manifest.json", "size": 100,
        "browser_download_url": format!(
            "https://github.com/penso/herdr-gpui/releases/download/{tag}/update-manifest.json"
        ),
    }]})
}

fn newest(releases: &[serde_json::Value]) -> Result<Release> {
    newest_release(|url, _| {
        if url == RELEASES_URL {
            page(releases)
        } else {
            page(&[])
        }
    })
}

#[test]
fn stable_channel_never_accepts_a_prerelease() -> anyhow::Result<()> {
    let beta = serde_json::to_vec(&release("v20260920.2", true))?;
    assert!(matches!(parse_release(&beta), Err(Error::UnstableRelease)));
    Ok(())
}

#[test]
fn beta_channel_offers_the_highest_version_of_either_kind() -> anyhow::Result<()> {
    // A beta newer than the latest stable release wins.
    let found = newest(&[release("v20260921.1", true), release("v20260920.1", false)])?;
    assert_eq!(found.version, "20260921.1");
    assert!(found.prerelease);
    // A stable release newer than every beta wins too, so beta testers are
    // never held back on an abandoned beta.
    let found = newest(&[release("v20260920.1", true), release("v20260922.1", false)])?;
    assert_eq!(found.version, "20260922.1");
    // Listing order is creation order; version order decides, numerically.
    let found = newest(&[
        release("v20260920.9", true),
        release("v20260920.10", true),
        release("v20260919.11", false),
    ])?;
    assert_eq!(found.version, "20260920.10");
    Ok(())
}

#[test]
fn beta_channel_skips_drafts_and_foreign_tags_but_validates_the_choice() -> anyhow::Result<()> {
    let mut draft = release("v20260930.1", true);
    draft["draft"] = true.into();
    let found = newest(&[
        draft,
        release("v99999999.1-rc.1", true),
        release("nightly", true),
        release("v20260920.1", true),
    ])?;
    assert_eq!(found.version, "20260920.1");

    let mut untrusted = release("v20260921.1", true);
    untrusted["assets"][0]["browser_download_url"] = "https://evil.test/a".into();
    assert!(matches!(
        newest(&[untrusted, release("v20260920.1", false)]),
        Err(Error::ReleaseAsset)
    ));

    for releases in [vec![], vec![release("nightly", true)]] {
        assert!(matches!(newest(&releases), Err(Error::NoPublishedRelease)));
    }
    Ok(())
}

#[test]
fn beta_listing_is_bounded() {
    let oversized = vec![b' '; RELEASE_LIST_LIMIT + 1];
    assert!(matches!(
        parse_releases(&oversized),
        Err(Error::MetadataLimit)
    ));
}

fn page(releases: &[serde_json::Value]) -> Result<Vec<u8>> {
    serde_json::to_vec(releases).map_err(Error::ReleaseJson)
}

#[test]
fn a_beta_behind_pages_of_android_releases_is_found() -> anyhow::Result<()> {
    let android: Vec<_> = (0..10)
        .map(|index| release(&format!("android-v20261210.{}", 500 + index), true))
        .collect();
    let mut requests = Vec::new();
    let found = newest_release(|url, limit| {
        assert_eq!(limit, RELEASE_LIST_LIMIT);
        requests.push(url.to_owned());
        if requests.len() < 3 {
            page(&android)
        } else {
            page(&[release("v20261209.2", true), release("v20261208.1", false)])
        }
    })?;
    assert_eq!(found.version, "20261209.2");
    assert_eq!(
        requests,
        [
            RELEASES_URL.to_owned(),
            format!("{RELEASES_URL}&page=2"),
            format!("{RELEASES_URL}&page=3"),
        ]
    );

    // A page reaching back to an earlier day settles it, and a listing without
    // any desktop release ends instead of following every page GitHub has.
    let mut calls = 0;
    newest_release(|_, _| {
        calls += 1;
        page(&[release("v20261209.2", true), release("v20261208.1", true)])
    })?;
    assert_eq!(calls, 1);
    let mut calls = 0;
    let none = newest_release(|_, _| {
        calls += 1;
        page(&android)
    });
    assert!(matches!(none, Err(Error::NoPublishedRelease)));
    assert_eq!(calls, RELEASES_MAX_PAGES);

    // A failed page is reported, never taken for "no newer release".
    let mut calls = 0;
    let failed = newest_release(|_, _| {
        calls += 1;
        if calls == 1 {
            page(&android)
        } else {
            Err(Error::HttpStatus(500))
        }
    });
    assert!(matches!(failed, Err(Error::HttpStatus(500))));
    Ok(())
}

#[test]
fn history_reads_back_to_the_installed_version_past_android_releases() -> anyhow::Result<()> {
    let pages = [
        page(&[
            release("android-v20261210.2", true),
            release("v20261210.9", true),
        ])?,
        page(&[
            release("android-v20261210.1", true),
            release("v20261209.2", true),
        ])?,
        page(&[release("v20261208.1", false), release("v20261207.1", false)])?,
    ];
    let mut calls = 0;
    let releases = history((20261208, 1), |_, _| {
        calls += 1;
        Ok(pages[calls - 1].clone())
    })?;
    assert_eq!(calls, 3);
    let versions: Vec<_> = releases
        .iter()
        .map(|release| release.version.as_str())
        .collect();
    assert_eq!(versions, ["v20261208.1", "v20261207.1"]);
    Ok(())
}

/// GitHub orders one day's releases by tag name as text, so `.99` is listed
/// before `.131`, and an older run can also publish last.
#[test]
fn a_newer_beta_of_the_same_day_on_the_next_page_is_found() -> anyhow::Result<()> {
    let pages = [
        vec![
            release("android-v20261210.501", true),
            release("v20261209.99", true),
        ],
        vec![release("android-v20261209.397", true)],
        vec![
            release("v20261209.131", true),
            release("v20261209.120", true),
        ],
        vec![release("v20261208.90", true)],
    ];
    let mut calls = 0;
    let found = newest_release(|_, _| {
        calls += 1;
        page(&pages[calls - 1])
    })?;
    assert_eq!(found.version, "20261209.131");
    assert_eq!(calls, pages.len());
    Ok(())
}
