use super::*;

fn request(platform: &str, bytes: &[u8]) -> Value {
    json!({"call": "verify_changelog", "platform": platform, "file": sync::text(bytes)})
}

#[test]
fn neither_a_forgery_nor_a_signed_relay_list_is_a_changelog() {
    let mut file =
        include_bytes!("../../../sheprd-relay-directory/src/tests/fixtures/relays-signed.json.sig")
            .to_vec();
    file.extend(include_bytes!(
        "../../../sheprd-relay-directory/src/tests/fixtures/relays-signed.json"
    ));
    for platform in ["ios", "android"] {
        assert_eq!(call(&request(platform, &file))["ok"]["verified"], false);
        assert_eq!(call(&request(platform, &[0; 100]))["ok"]["verified"], false);
    }
}

#[test]
fn only_bounded_mobile_files_can_be_checked() {
    for size in [0, 64, 65 + 512 * 1024] {
        assert_eq!(
            refused(&request("android", &vec![0; size]))["kind"],
            "bounds"
        );
    }
    assert_eq!(refused(&request("linux", &[0; 100]))["kind"], "bounds");
}
