//! `sheprd://share`: a shared session's page, from its Continue in Sheprd
//! button, read strictly since any web page can send one, and never shown
//! with its secret.

use super::*;
use sheprd_chat_protocol::sharing::admission::MAX_LINK_BYTES;

const SECRET: &str = "eyJ2ZXJzaW9uIjoxfQ_abc-DEF";

/// The link as the page builds it, with `encodeURIComponent`.
fn share_url(link: &str) -> String {
    let encoded: String = link
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' => {
                char::from(b).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect();
    format!("sheprd://share?link={encoded}")
}

#[test]
fn a_share_link_names_the_page_and_reads_back() {
    let page = format!("https://x.sheprd-relay.dev/share/#{SECRET}");
    let link = Link::parse(&share_url(&page)).unwrap();
    let Link::Share { link: share } = &link else {
        panic!("{link:?}");
    };
    assert_eq!(share.expose(), page);
    assert_eq!(share.host(), "x.sheprd-relay.dev");
    assert_eq!(Link::parse(&link.to_url()).unwrap(), link);
    // The secret never shows in what is logged.
    assert!(!format!("{link:?}").contains(SECRET));
    assert!(format!("{link:?}").contains("x.sheprd-relay.dev"));
}

#[test]
fn snapshots_deeper_paths_and_split_fragments_are_share_links() {
    for page in [
        format!("https://relay.example.org/path/share/#s.{SECRET}"),
        format!("https://relay.example.org:8443/share/#{SECRET}.{SECRET}"),
    ] {
        let link = Link::parse(&share_url(&page)).unwrap();
        assert!(matches!(link, Link::Share { .. }), "{page}");
    }
}

#[test]
fn anything_but_a_share_page_with_a_secret_is_refused() {
    for page in [
        format!("http://relay.example.org/share/#{SECRET}"),
        format!("ftp://relay.example.org/share/#{SECRET}"),
        format!("https://me@relay.example.org/share/#{SECRET}"),
        format!("https://relay.example.org/share/?q=1#{SECRET}"),
        format!("https://relay.example.org/other/#{SECRET}"),
        format!("https://relay.example.org/share/card#{SECRET}"),
        "https://relay.example.org/share/".to_owned(),
        "https://relay.example.org/share/#".to_owned(),
        "https://relay.example.org/share/#s.".to_owned(),
        "https://relay.example.org/share/#...".to_owned(),
        "https://relay.example.org/share/#a%20b".to_owned(),
        "https://relay.example.org/share/#<script>".to_owned(),
        format!("https://relay.example.org/share/#{SECRET}\n"),
        "file:///etc/passwd".to_owned(),
        "not a link".to_owned(),
    ] {
        assert_eq!(Link::parse(&share_url(&page)), Err(Error::Share), "{page}");
    }
}

#[test]
fn a_share_link_takes_only_its_one_parameter() {
    let page = share_url(&format!("https://relay.example.org/share/#{SECRET}"));
    assert_eq!(
        Link::parse("sheprd://share"),
        Err(Error::MissingParameter("link"))
    );
    assert_eq!(
        Link::parse(&format!("{page}&path=/tmp")),
        Err(Error::UnknownParameter("path".into()))
    );
    let repeated = page.replacen("sheprd://share?", "sheprd://share?link=x&", 1);
    assert_eq!(
        Link::parse(&repeated),
        Err(Error::DuplicateParameter("link"))
    );
    assert_eq!(
        Link::parse(&format!("{page}#frag")),
        Err(Error::UnexpectedPart)
    );
}

#[test]
fn long_share_links_fit_and_other_actions_stay_short() {
    // The longest share link, percent-encoded in full, still parses.
    let prefix = "https://relay.example.org/share/#";
    let longest = format!("{prefix}{}", "A".repeat(MAX_LINK_BYTES - prefix.len()));
    let encoded = format!(
        "sheprd://share?link={}",
        longest
            .bytes()
            .map(|b| format!("%{b:02X}"))
            .collect::<String>()
    );
    assert!(encoded.len() > MAX_LINK);
    assert!(matches!(Link::parse(&encoded), Ok(Link::Share { .. })));
    // One byte more is not a share link.
    let over = format!("{longest}A");
    assert_eq!(Link::parse(&share_url(&over)), Err(Error::Share));
    // Past the share bound, nothing is read at all.
    assert_eq!(
        Link::parse(&format!("sheprd://share?link={}", "A".repeat(MAX_SHARE))),
        Err(Error::TooLong)
    );
    // Another action keeps the short bound.
    assert_eq!(
        Link::parse(&format!("sheprd://device?id={}", "a".repeat(MAX_LINK))),
        Err(Error::TooLong)
    );
}
