use super::*;
use crate::web::render::home::urlencode;

#[test]
fn raw_html_in_agent_text_is_shown_as_text() {
    let html = markdown("hello <script>alert(1)</script> <b>x</b>").into_string();
    assert!(!html.contains("<script>"));
    assert!(html.contains("&lt;script&gt;"));
    assert!(!html.contains("<b>"));
}

#[test]
fn only_safe_link_schemes_keep_their_target() {
    let html = markdown("[a](javascript:alert(1)) [b](https://example.com) [c](data:text/html,x)")
        .into_string();
    assert!(!html.contains("javascript:"));
    assert!(!html.contains("data:text"));
    assert!(html.contains(r#"href="https://example.com""#));
    assert!(html.contains("noopener"));
}

#[test]
fn ids_are_percent_encoded_for_urls() {
    assert_eq!(urlencode("w1:p 2/x"), "w1%3Ap%202%2Fx");
    assert_eq!(urlencode("plain-id_1.2~"), "plain-id_1.2~");
}

#[test]
fn images_in_agent_text_become_links_that_load_nothing() {
    let html = markdown("![pixel](https://tracker.example/p.gif?chat=1)").into_string();
    assert!(!html.contains("<img"));
    assert!(html.contains(r#"href="https://tracker.example/p.gif?chat=1""#));
    assert!(html.contains("pixel"));
}

#[test]
fn action_buttons_draw_as_buttons_only_for_safe_links() {
    let html = chat::agent_text(
        "Ready.\n::button[Install](https://x.test/ota)\n::button[Two](https://y.test)\n::button[Bad](javascript:alert)",
    )
    .into_string();
    assert!(
        html.contains(r#"class="action-btn action-btn-primary" href="https://x.test/ota""#),
        "{html}"
    );
    assert!(
        html.contains(r#"class="action-btn" href="https://y.test""#),
        "{html}"
    );
    assert!(!html.contains("javascript:"), "{html}");
    assert!(!html.contains("::button"), "{html}");
}

#[test]
fn a_button_row_keeps_reference_links_across_it() {
    let html = chat::agent_text(
        "See [Review][pr].\n::button[Open](https://x.test)\n\n[pr]: https://github.com/o/r/pull/1",
    )
    .into_string();
    assert!(
        html.contains(r#"href="https://github.com/o/r/pull/1""#),
        "{html}"
    );
    assert!(html.contains("action-btn"), "{html}");
}

#[test]
fn definitions_never_show_inside_an_open_code_block() {
    let html = chat::agent_text(
        "[pr]: https://github.com/o/r/pull/1\nSee [Review][pr].\n::button[Open](https://x.test)\n```\nstill streaming",
    )
    .into_string();
    assert!(
        html.contains(r#"href="https://github.com/o/r/pull/1""#),
        "{html}"
    );
    let code = &html[html.find("<code").unwrap()..];
    assert!(!code.contains("[pr]"), "{html}");
    assert!(!code.contains("github.com"), "{html}");
}

#[test]
fn an_expired_button_opens_nothing_and_a_later_one_names_its_expiry() {
    let html = chat::agent_text(
        "::button[Old](https://x.test/old){expires=2000-01-01T00:00:00Z}\n::button[New](https://x.test/new){expires=2999-01-01T00:00:00Z}",
    )
    .into_string();
    assert!(
        html.contains(r#"<span class="action-btn action-btn-expired" aria-disabled="true""#),
        "{html}"
    );
    assert!(!html.contains("https://x.test/old"), "{html}");
    assert!(
        html.contains(r#"href="https://x.test/new" target="_blank" rel="noopener noreferrer" data-expires="32472144000""#),
        "{html}"
    );
}
