//! `/.herdr/`, the kit folder's name before the Sheprd rename, keeps
//! answering beside `/.sheprd/`, so pages written for it still load the kit,
//! still get one bridge, and can still send.
use super::*;

#[test]
fn the_old_folder_serves_the_kit_bridge_and_send() {
    let dir = plain_tempdir();
    let site = dir.path().join("site");
    std::fs::create_dir_all(&site).unwrap();
    std::fs::write(site.join("index.html"), "<h1>ok</h1>").unwrap();
    let file = LocalFile::new(&site.join("index.html").canonicalize().unwrap(), None).unwrap();
    let mut loopback = Loopback::default();
    let url = loopback
        .register(ServedPage {
            file,
            recipient: None,
            daemon: None,
            window: None,
        })
        .unwrap();
    let port = loopback.port().unwrap();
    let token = extract_token(&url);

    for folder in ["/.sheprd/", "/.herdr/"] {
        for name in ["kit.css", "kit.js", "theme.css", "bridge.js"] {
            for path in [
                format!("{folder}{name}"),
                format!("/p/{token}{folder}{name}"),
            ] {
                let res = get(port, &path, "");
                assert_eq!(res.status, 200, "{path}");
                // The theme is empty until a window sets one.
                assert!(name == "theme.css" || !res.body.is_empty(), "{path}");
            }
        }
        let res = get(port, &format!("{folder}other.js"), "");
        assert_eq!(res.status, 404, "{folder}other.js");
    }

    let origin = format!("Origin: http://127.0.0.1:{port}\r\n");
    for folder in [".sheprd", ".herdr"] {
        let posted = post_json(
            port,
            &format!("/p/{token}/{folder}/send"),
            r#"{"kind":"send","summary":"Picked B"}"#,
            &origin,
        );
        assert_eq!(posted.status, 202, "{folder}");
    }
    assert_eq!(
        post_json(
            port,
            &format!("/p/{token}/.other/send"),
            r#"{"kind":"send","summary":"Picked B"}"#,
            &origin,
        )
        .status,
        404
    );
}

#[test]
fn a_page_that_loads_the_bridge_under_either_name_gets_no_second_one() {
    for page in [
        "<!doctype html><script src=\"/.sheprd/bridge.js\"></script><body>hi</body>",
        "<!doctype html><script src=\"/.herdr/bridge.js\"></script><body>hi</body>",
    ] {
        assert_eq!(inject_bridge(page.as_bytes().to_vec()), page.as_bytes());
    }
}
