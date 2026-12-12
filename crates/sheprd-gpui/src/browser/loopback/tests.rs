#![allow(clippy::unwrap_used)]

use super::{
    Loopback, ServedPage,
    http::{MAX_HEADER_BYTES, MAX_POST_BYTES, inject_bridge},
};
use crate::{
    browser::{Feedback, FeedbackKey, LocalFile, Scope},
    config::Theme,
    window::NoticeCard,
};
use std::{
    io::{Read, Write},
    net::TcpStream,
    path::Path,
    time::Duration,
};

struct RawResponse {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl RawResponse {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    fn body_str(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

fn send_raw(port: u16, request: &[u8]) -> RawResponse {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    stream.write_all(request).unwrap();
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = std::str::from_utf8(&raw[..split]).unwrap();
    let body = raw[split + 4..].to_vec();
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap();
    let status = status_line
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse::<u16>()
        .unwrap();
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .collect();
    RawResponse {
        status,
        headers,
        body,
    }
}

fn get(port: u16, path: &str, extra_headers: &str) -> RawResponse {
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{extra_headers}\r\n");
    send_raw(port, req.as_bytes())
}

fn post_json(port: u16, path: &str, body: &str, extra_headers: &str) -> RawResponse {
    let req = format!(
        "POST {path} HTTP/1.1\r\n\
         Host: 127.0.0.1:{port}\r\n\
         Content-Type: application/json\r\n\
         Content-Length: {}\r\n\
         {extra_headers}\r\n\
         {body}",
        body.len()
    );
    send_raw(port, req.as_bytes())
}

fn extract_token(url: &str) -> &str {
    let after = url.split("/p/").nth(1).unwrap();
    after.split('/').next().unwrap()
}

fn plain_tempdir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("sheprd-loopback-")
        .tempdir()
        .unwrap()
}

#[test]
fn serves_local_html_assets_markdown_kit_and_bridge() {
    let dir = plain_tempdir();
    let site = dir.path().join("site");
    std::fs::create_dir_all(site.join("sub")).unwrap();
    std::fs::write(
        site.join("index.html"),
        "<!doctype html><html><head><title>Hi</title></head><body>ok</body></html>",
    )
    .unwrap();
    std::fs::write(site.join("sub/app.css"), "body{color:red}").unwrap();
    std::fs::write(site.join("notes.md"), "# Heading\n\n<script>bad()</script>").unwrap();

    let file = LocalFile::new(&site.join("index.html").canonicalize().unwrap(), None).unwrap();
    let mut loopback = Loopback::default();
    loopback.set_theme(&Theme::default());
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
    assert_eq!(token.len(), 64);
    assert_eq!(url, format!("http://127.0.0.1:{port}/p/{token}/index.html"));

    // HTML gets the loopback bridge injected into <head>.
    let html = get(port, &format!("/p/{token}/index.html"), "");
    assert_eq!(html.status, 200);
    assert_eq!(
        html.header("content-type"),
        Some("text/html; charset=utf-8")
    );
    assert_eq!(html.header("cache-control"), Some("no-store"));
    assert_eq!(html.header("x-content-type-options"), Some("nosniff"));
    assert!(
        html.body_str()
            .contains(r#"<head><script src="/.sheprd/bridge.js"></script><title>Hi</title>"#)
    );

    // HEAD returns headers and content length without body.
    let head = send_raw(
        port,
        format!("HEAD /p/{token}/index.html HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").as_bytes(),
    );
    assert_eq!(head.status, 200);
    assert!(head.body.is_empty());
    assert_eq!(
        head.header("content-length"),
        Some(html.body.len().to_string().as_str())
    );

    // Bare `/p/<token>` redirects to `/p/<token>/`.
    let bare = get(port, &format!("/p/{token}"), "");
    assert_eq!(bare.status, 302);
    assert_eq!(
        bare.header("location"),
        Some(format!("/p/{token}/").as_str())
    );

    // Subfolder CSS asset is served verbatim.
    let css = get(port, &format!("/p/{token}/sub/app.css"), "");
    assert_eq!(css.status, 200);
    assert_eq!(css.header("content-type"), Some("text/css; charset=utf-8"));
    assert_eq!(css.body_str(), "body{color:red}");

    // Markdown renders sanitized HTML with no bridge script injected.
    let md = get(port, &format!("/p/{token}/notes.md"), "");
    assert_eq!(md.status, 200);
    assert_eq!(md.header("content-type"), Some("text/html; charset=utf-8"));
    let md_body = md.body_str();
    assert!(md_body.contains("<h1 id=\"user-content-heading\">Heading</h1>"));
    assert!(md_body.contains("img-src 'self'"));
    assert!(!md_body.contains("<script"));

    // Kit and bridge assets work both root-relative and token-relative.
    for (path, kind) in [
        ("/.sheprd/kit.css", "text/css; charset=utf-8"),
        ("/.sheprd/kit.js", "text/javascript; charset=utf-8"),
        ("/.sheprd/theme.css", "text/css; charset=utf-8"),
        ("/.sheprd/bridge.js", "text/javascript; charset=utf-8"),
        (
            &format!("/p/{token}/.sheprd/kit.css"),
            "text/css; charset=utf-8",
        ),
    ] {
        let res = get(port, path, "");
        assert_eq!(res.status, 200, "{path}");
        assert_eq!(res.header("content-type"), Some(kind), "{path}");
        assert!(!res.body.is_empty(), "{path}");
    }

    // Unknown token and non-token paths return 404.
    assert_eq!(get(port, "/p/not-a-valid-token/index.html", "").status, 404);
    assert_eq!(
        get(port, &format!("/p/{}/index.html", "0".repeat(64)), "").status,
        404
    );
    assert_eq!(get(port, "/index.html", "").status, 404);

    // Unsupported methods return 405.
    let del = send_raw(
        port,
        format!("DELETE /p/{token}/index.html HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n")
            .as_bytes(),
    );
    assert_eq!(del.status, 405);
}

#[test]
fn rejects_bad_host_and_web_origins() {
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
    let page_path = format!("/p/{token}/index.html");
    let send_path = format!("/p/{token}/.sheprd/send");

    // DNS rebinding & bad Host headers.
    for raw_host in [
        "",
        "Host: evil.test\r\n",
        &format!("Host: localhost:{port}\r\n"),
        "Host: 127.0.0.1:1\r\n",
        &format!("Host: 127.0.0.1:{port}\r\nHost: evil.test\r\n"),
    ] {
        let req = format!("GET {page_path} HTTP/1.1\r\n{raw_host}\r\n");
        assert_eq!(send_raw(port, req.as_bytes()).status, 403, "{raw_host:?}");
    }

    // Web origins on GET are refused; same-origin and null are allowed.
    for bad in [
        "Origin: https://evil.test\r\n",
        "Referer: https://evil.test/\r\n",
        &format!("Origin: http://127.0.0.1:{port}.evil.test\r\n"),
    ] {
        assert_eq!(get(port, &page_path, bad).status, 403, "{bad:?}");
    }
    assert_eq!(
        get(
            port,
            &page_path,
            &format!("Origin: http://127.0.0.1:{port}\r\n")
        )
        .status,
        200
    );
    assert_eq!(get(port, &page_path, "Origin: null\r\n").status, 200);

    // POST refuses web origins, null origin, cross-token referer, and non-JSON content types.
    let valid_body = r#"{"kind":"send","summary":"Picked A"}"#;
    assert_eq!(
        post_json(
            port,
            &send_path,
            valid_body,
            "Origin: https://evil.test\r\n"
        )
        .status,
        403
    );
    assert_eq!(
        post_json(port, &send_path, valid_body, "Origin: null\r\n").status,
        403
    );
    let wrong_token = "f".repeat(64);
    assert_eq!(
        post_json(
            port,
            &send_path,
            valid_body,
            &format!("Referer: http://127.0.0.1:{port}/p/{wrong_token}/index.html\r\n")
        )
        .status,
        403
    );
    let non_json = format!(
        "POST {send_path} HTTP/1.1\r\n\
         Host: 127.0.0.1:{port}\r\n\
         Origin: http://127.0.0.1:{port}\r\n\
         Content-Type: text/plain\r\n\
         Content-Length: {}\r\n\r\n\
         {valid_body}",
        valid_body.len()
    );
    assert_eq!(send_raw(port, non_json.as_bytes()).status, 403);
}

#[test]
fn refuses_path_traversal_dot_files_symlinks_and_size_limits() {
    let dir = plain_tempdir();
    let site = dir.path().join("site");
    std::fs::create_dir_all(site.join(".hidden")).unwrap();
    std::fs::write(site.join("index.html"), "<h1>ok</h1>").unwrap();
    std::fs::write(site.join(".env"), "SECRET=1").unwrap();
    std::fs::write(site.join(".hidden/a.txt"), "nope").unwrap();
    std::fs::write(dir.path().join("secret.txt"), "outside").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.path().join("secret.txt"), site.join("escape.txt")).unwrap();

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

    for path in [
        format!("/p/{token}/../secret.txt"),
        format!("/p/{token}/%2e%2e/secret.txt"),
        format!("/p/{token}/.env"),
        format!("/p/{token}/.hidden/a.txt"),
    ] {
        assert_eq!(get(port, &path, "").status, 404, "{path}");
    }
    #[cfg(unix)]
    assert_eq!(get(port, &format!("/p/{token}/escape.txt"), "").status, 403);

    // Oversized POST body -> 413.
    let send_path = format!("/p/{token}/.sheprd/send");
    let huge = format!(
        "POST {send_path} HTTP/1.1\r\n\
         Host: 127.0.0.1:{port}\r\n\
         Content-Type: application/json\r\n\
         Content-Length: {}\r\n\r\n",
        MAX_POST_BYTES + 1
    );
    assert_eq!(send_raw(port, huge.as_bytes()).status, 413);

    // Missing Content-Length on POST -> 411.
    let no_len = format!(
        "POST {send_path} HTTP/1.1\r\n\
         Host: 127.0.0.1:{port}\r\n\
         Content-Type: application/json\r\n\r\n"
    );
    assert_eq!(send_raw(port, no_len.as_bytes()).status, 411);

    // Transfer-Encoding on POST -> 400.
    let chunked = format!(
        "POST {send_path} HTTP/1.1\r\n\
         Host: 127.0.0.1:{port}\r\n\
         Content-Type: application/json\r\n\
         Transfer-Encoding: chunked\r\n\r\n0\r\n\r\n"
    );
    assert_eq!(send_raw(port, chunked.as_bytes()).status, 400);

    // Oversized headers -> 431.
    let big_header = format!(
        "GET /p/{token}/index.html HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Pad: {}\r\n\r\n",
        "a".repeat(MAX_HEADER_BYTES)
    );
    assert_eq!(send_raw(port, big_header.as_bytes()).status, 431);
}

#[test]
fn post_send_accepts_only_valid_sent_reports_and_replaces_unconfirmed() {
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
    let send_path = format!("/p/{token}/.sheprd/send");
    let origin = format!("Origin: http://127.0.0.1:{port}\r\n");

    // Non-Send reports and malformed payloads are rejected with 400.
    for invalid in [
        "not json",
        r#"{"kind":"cancel"}"#,
        r#"{"kind":"send","summary":"   "}"#,
        &format!(
            r#"{{"kind":"send","summary":"big","data":"{}"}}"#,
            "x".repeat(9000)
        ),
    ] {
        assert_eq!(
            post_json(port, &send_path, invalid, &origin).status,
            400,
            "{invalid}"
        );
    }
    assert!(!loopback.drain());
    assert_eq!(loopback.pending_len(), 0);

    // Valid Send is accepted (202) and waits in the confirmation queue.
    let first = post_json(
        port,
        &send_path,
        r#"{"kind":"send","summary":"Picked variant A","data":{"variant":"A"}}"#,
        &origin,
    );
    assert_eq!(first.status, 202);
    assert!(loopback.drain());
    assert_eq!(loopback.pending_len(), 1);

    // A second Send from the same page replaces the unconfirmed first result.
    let second = post_json(
        port,
        &send_path,
        r#"{"kind":"send","summary":"Picked variant B","data":{"variant":"B"}}"#,
        &origin,
    );
    assert_eq!(second.status, 202);
    assert!(loopback.drain());
    assert_eq!(loopback.pending_len(), 1);
    let (pending, count) = loopback.front_for(1, &[1]).unwrap();
    assert_eq!(count, 1);
    assert_eq!(pending.summary, "Picked variant B");
    assert_eq!(pending.data, r#"{"variant":"B"}"#);
}

#[gpui::test]
fn end_to_end_send_requires_explicit_confirmation_in_window(cx: &mut gpui::TestAppContext) {
    let dir = plain_tempdir();
    let site = dir.path().join("site");
    std::fs::create_dir_all(&site).unwrap();
    std::fs::write(
        site.join("mockup.html"),
        "<!doctype html><meta charset=\"utf-8\"><script src=\"/.sheprd/kit.js\"></script>",
    )
    .unwrap();
    let file = LocalFile::new(&site.join("mockup.html").canonicalize().unwrap(), None).unwrap();
    let recipient = FeedbackKey {
        scope: Scope::local(Path::new("/tmp/test-loopback.sock")),
        pane_id: "pane-42".into(),
    };

    let (view, cx) = cx.add_window_view(crate::sidebar::layout_tests::fixture_window);

    let url = cx.update(|_, cx| {
        cx.default_global::<Loopback>()
            .register(ServedPage {
                file,
                recipient: Some(recipient.clone()),
                daemon: Some(Path::new("/tmp/test-loopback.sock").to_owned()),
                window: None,
            })
            .unwrap()
    });
    let port = cx.update(|_, cx| cx.global::<Loopback>().port().unwrap());
    let token = extract_token(&url);

    // Page loads with injected bridge script.
    let fetched = get(port, &format!("/p/{token}/mockup.html"), "");
    assert_eq!(fetched.status, 200);
    assert!(
        fetched
            .body_str()
            .starts_with(r#"<!doctype html><script src="/.sheprd/bridge.js"></script>"#)
    );

    // Page posts a result via `/.sheprd/send`.
    let send_path = format!("/p/{token}/.sheprd/send");
    let posted = post_json(
        port,
        &send_path,
        r#"{"kind":"send","summary":"Picked compact header","data":{"variant":"B"}}"#,
        &format!(
            "Origin: http://127.0.0.1:{port}\r\nReferer: http://127.0.0.1:{port}/p/{token}/mockup.html\r\n"
        ),
    );
    assert_eq!(posted.status, 202);

    // Polling moves it into the window's confirmation card, NOT directly to Feedback.
    let first_id = cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.poll_browser(window, cx);
            assert!(view.notice_shown(NoticeCard::PageResult));
            view.browser.loopback_result.as_ref().unwrap().0.id
        })
    });
    cx.update(|_, cx| {
        assert_eq!(cx.default_global::<Feedback>().take(&recipient), None);
    });

    // Dismissing discards the result without delivering anything.
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.dismiss_loopback_result(first_id, window, cx);
            assert!(!view.notice_shown(NoticeCard::PageResult));
        });
        assert_eq!(cx.default_global::<Feedback>().take(&recipient), None);
    });

    // Posting again and explicitly confirming delivers the prompt to Feedback.
    let posted_again = post_json(
        port,
        &send_path,
        r#"{"kind":"send","summary":"Picked compact header","data":{"variant":"B"}}"#,
        &format!("Origin: http://127.0.0.1:{port}\r\n"),
    );
    assert_eq!(posted_again.status, 202);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.poll_browser(window, cx);
            let id = view.browser.loopback_result.as_ref().unwrap().0.id;
            view.confirm_loopback_result(id, window, cx);
            assert!(!view.notice_shown(NoticeCard::PageResult));
        });
    });
    let delivered = cx.update(|_, cx| cx.default_global::<Feedback>().take(&recipient));
    let notes = delivered.unwrap();
    assert!(notes.contains("mockup.html"));
    assert!(notes.contains("The page sent a result: \"Picked compact header\""));
    assert!(notes.contains(r#"{"variant":"B"}"#));
}

#[gpui::test]
fn confirm_does_not_deliver_to_different_host_sharing_pane_id(cx: &mut gpui::TestAppContext) {
    use crate::sidebar::layout_tests::{fixture_window, snapshot};
    use std::sync::Arc;

    let dir = plain_tempdir();
    let site = dir.path().join("site");
    std::fs::create_dir_all(&site).unwrap();
    std::fs::write(site.join("mockup.html"), "<!doctype html><h1>hi</h1>").unwrap();
    let file = LocalFile::new(&site.join("mockup.html").canonicalize().unwrap(), None).unwrap();
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        // Simulate switching to a different host that also has pane `p1`.
        let mut shown = snapshot(10);
        shown.panes = serde_json::from_value(serde_json::json!([{
            "pane_id": "p1", "workspace_id": "w0", "tab_id": "t0", "label": "shell",
            "cwd": "/tmp", "foreground_cwd": null, "focused": true, "right_click_passthrough": false
        }]))
        .unwrap();
        view.live.snapshot = Some(Arc::new(shown));
        view
    });
    let active_scope = view.read_with(cx, |view, _| {
        crate::browser::scope(&view.endpoints[view.selected_endpoint])
    });
    let original_scope = Scope::local(Path::new("/tmp/original-herdr.sock"));
    assert_ne!(active_scope, original_scope);
    let original_recipient = FeedbackKey {
        scope: original_scope,
        pane_id: "p1".into(),
    };
    let wrong_host_recipient = FeedbackKey {
        scope: active_scope,
        pane_id: "p1".into(),
    };

    let (url, port) = cx.update(|_, cx| {
        let loopback = cx.default_global::<Loopback>();
        let url = loopback
            .register(ServedPage {
                file,
                recipient: Some(original_recipient.clone()),
                // Absent daemon path (default Herdr 1 session) must still bind
                // confirmation strictly to `recipient.scope`.
                daemon: None,
                window: None,
            })
            .unwrap();
        (url, loopback.port().unwrap())
    });
    let token = extract_token(&url);
    let posted = post_json(
        port,
        &format!("/p/{token}/.sheprd/send"),
        r#"{"kind":"send","summary":"Scoped result","data":{"ok":true}}"#,
        &format!("Origin: http://127.0.0.1:{port}\r\n"),
    );
    assert_eq!(posted.status, 202);

    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.poll_browser(window, cx);
            let id = view.browser.loopback_result.as_ref().unwrap().0.id;
            view.confirm_loopback_result(id, window, cx);
        });
    });

    cx.update(|_, cx| {
        let feedback = cx.default_global::<Feedback>();
        assert_eq!(
            feedback.take(&wrong_host_recipient),
            None,
            "result must never be delivered to a different host sharing pane_id"
        );
        let kept = feedback.take(&original_recipient).unwrap();
        assert!(kept.contains("Scoped result"));
    });
}

#[test]
fn slow_request_does_not_delay_server_shutdown() {
    use std::{
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        time::Instant,
    };

    let server = super::server::Server::start(String::new()).unwrap();
    let port = server.port();

    // Open a slow-drip connection that keeps trickling header bytes without
    // finishing the request, mimicking a client trying to stall shutdown.
    let mut stalled = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stalled.write_all(b"GET /p/").unwrap();
    stalled.flush().unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let drip_stop = stop.clone();
    let drip = std::thread::spawn(move || {
        while !drip_stop.load(Ordering::Relaxed) {
            if stalled.write_all(b"a").is_err() {
                break;
            }
            let _ = stalled.flush();
            std::thread::sleep(Duration::from_millis(20));
        }
    });
    std::thread::sleep(Duration::from_millis(50));

    let started = Instant::now();
    drop(server);
    let elapsed = started.elapsed();
    stop.store(true, Ordering::Relaxed);
    let _ = drip.join();
    assert!(
        elapsed < Duration::from_secs(2),
        "Server::drop waited {elapsed:?} for a slow-drip peer"
    );
}

mod legacy_paths;

#[test]
fn inject_bridge_places_script_cleanly() {
    let with_head = String::from_utf8(inject_bridge(
        b"<!doctype html><html><HEAD lang=\"en\"><title>T</title></HEAD></html>".to_vec(),
    ))
    .unwrap();
    assert_eq!(
        with_head,
        r#"<!doctype html><html><HEAD lang="en"><script src="/.sheprd/bridge.js"></script><title>T</title></HEAD></html>"#
    );

    let doctype_only = String::from_utf8(inject_bridge(
        b"<!doctype html>\n<meta charset=\"utf-8\">".to_vec(),
    ))
    .unwrap();
    assert_eq!(
        doctype_only,
        "<!doctype html><script src=\"/.sheprd/bridge.js\"></script>\n<meta charset=\"utf-8\">"
    );

    let already = b"<!doctype html><script src=\"/.herdr/bridge.js\"></script><body>hi</body>";
    assert_eq!(inject_bridge(already.to_vec()), already);
}

#[test]
fn theme_switch_updates_served_theme_css_and_example_page_loads() {
    let dir = plain_tempdir();
    let site = dir.path().join("site");
    std::fs::create_dir_all(&site).unwrap();
    let example =
        include_str!("../../../../../skills/herdr-gpui-browser/examples/instagram-fetch.html");
    std::fs::write(site.join("instagram-fetch.html"), example).unwrap();
    let file = LocalFile::new(
        &site.join("instagram-fetch.html").canonicalize().unwrap(),
        None,
    )
    .unwrap();

    let dark = Theme {
        background: 0x15_171a,
        ..Theme::default()
    };
    let light = Theme {
        background: 0xfb_fcf8,
        ..Theme::default()
    };

    let mut loopback = Loopback::default();
    loopback.set_theme(&dark);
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

    let page = get(port, &format!("/p/{token}/instagram-fetch.html"), "");
    assert_eq!(page.status, 200);
    let html = page.body_str();
    let bridge_pos = html
        .find(r#"<script src="/.sheprd/bridge.js"></script>"#)
        .unwrap();
    let kit_pos = html
        .find(r#"<script src="/.sheprd/kit.js"></script>"#)
        .unwrap();
    // The bridge must load before kit.js so `SheprdKit.inSheprd` is true.
    assert!(bridge_pos < kit_pos);

    let dark_css = get(port, "/.sheprd/theme.css", "");
    assert_eq!(dark_css.status, 200);
    assert!(dark_css.body_str().contains("color-scheme: dark;"));
    assert!(dark_css.body_str().contains("--hk-bg: #15171a;"));

    loopback.set_theme(&light);
    let light_css = get(port, "/.sheprd/theme.css", "");
    assert_eq!(light_css.status, 200);
    assert!(light_css.body_str().contains("color-scheme: light;"));
    assert!(light_css.body_str().contains("--hk-bg: #fbfcf8;"));
}
