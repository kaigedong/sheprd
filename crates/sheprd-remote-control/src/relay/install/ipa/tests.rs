#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use std::io::Write as _;

/// A binary property list holding one dictionary of `pairs`: keys ASCII,
/// values ASCII or, when not, UTF-16.
pub(crate) fn bplist(pairs: &[(&str, &str)]) -> Vec<u8> {
    fn object(text: &str) -> Vec<u8> {
        let (kind, body, count) = if text.is_ascii() {
            (0x50, text.as_bytes().to_vec(), text.len())
        } else {
            let units: Vec<u16> = text.encode_utf16().collect();
            let body = units.iter().flat_map(|unit| unit.to_be_bytes()).collect();
            (0x60, body, units.len())
        };
        let mut out = if count < 15 {
            vec![kind | u8::try_from(count).unwrap()]
        } else {
            vec![kind | 0x0f, 0x10, u8::try_from(count).unwrap()]
        };
        out.extend(body);
        out
    }
    let count = pairs.len();
    let mut objects = vec![
        std::iter::once(0xd0 | u8::try_from(count).unwrap())
            .chain((1..=2 * count).map(|index| u8::try_from(index).unwrap()))
            .collect::<Vec<u8>>(),
    ];
    objects.extend(pairs.iter().map(|(key, _)| object(key)));
    objects.extend(pairs.iter().map(|(_, value)| object(value)));
    let mut out = b"bplist00".to_vec();
    let mut offsets = Vec::new();
    for object in &objects {
        offsets.push(u16::try_from(out.len()).unwrap());
        out.extend(object);
    }
    let table = out.len() as u64;
    for offset in offsets {
        out.extend(offset.to_be_bytes());
    }
    out.extend([0; 6]);
    out.extend([2, 1]);
    out.extend((objects.len() as u64).to_be_bytes());
    out.extend(0u64.to_be_bytes());
    out.extend(table.to_be_bytes());
    out
}

/// A ZIP archive of `entries`, each stored or deflated.
pub(crate) fn zip(entries: &[(&str, &[u8], bool)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut directory = Vec::new();
    for (name, data, deflate) in entries {
        let packed = if *deflate {
            let mut encoder =
                flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
            encoder.write_all(data).unwrap();
            encoder.finish().unwrap()
        } else {
            data.to_vec()
        };
        let method: u16 = if *deflate { 8 } else { 0 };
        let offset = u32::try_from(out.len()).unwrap();
        let (packed_len, len) = (
            u32::try_from(packed.len()).unwrap(),
            u32::try_from(data.len()).unwrap(),
        );
        let name_len = u16::try_from(name.len()).unwrap();
        out.extend(b"PK\x03\x04");
        out.extend(20u16.to_le_bytes());
        out.extend(0u16.to_le_bytes());
        out.extend(method.to_le_bytes());
        out.extend([0; 8]);
        out.extend(packed_len.to_le_bytes());
        out.extend(len.to_le_bytes());
        out.extend(name_len.to_le_bytes());
        out.extend(0u16.to_le_bytes());
        out.extend(name.as_bytes());
        out.extend(&packed);
        directory.extend(b"PK\x01\x02");
        directory.extend([20, 0, 20, 0, 0, 0]);
        directory.extend(method.to_le_bytes());
        directory.extend([0; 8]);
        directory.extend(packed_len.to_le_bytes());
        directory.extend(len.to_le_bytes());
        directory.extend(name_len.to_le_bytes());
        directory.extend([0; 12]);
        directory.extend(offset.to_le_bytes());
        directory.extend(name.as_bytes());
    }
    let at = u32::try_from(out.len()).unwrap();
    let count = u16::try_from(entries.len()).unwrap();
    out.extend(&directory);
    out.extend(b"PK\x05\x06");
    out.extend([0; 4]);
    out.extend(count.to_le_bytes());
    out.extend(count.to_le_bytes());
    out.extend(u32::try_from(directory.len()).unwrap().to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend(b"\x05\x00a com");
    out
}

/// An `.ipa` whose app says `pairs` in its `Info.plist`.
pub(crate) fn ipa(pairs: &[(&str, &str)], deflate: bool) -> Vec<u8> {
    let plist = bplist(pairs);
    zip(&[
        ("Payload/", b"", false),
        (
            "Payload/Sheprd.app/Sheprd",
            b"\xcf\xfa\xed\xfe binary",
            true,
        ),
        (
            "Payload/Sheprd.app/Frameworks/X.framework/Info.plist",
            b"not this",
            false,
        ),
        ("Payload/Sheprd.app/Info.plist", &plist, deflate),
    ])
}

fn read(bytes: &[u8]) -> io::Result<App> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.ipa");
    std::fs::write(&path, bytes).unwrap();
    app(&path).map(|(app, _)| app)
}

const SHEPRD: &[(&str, &str)] = &[
    ("CFBundleIdentifier", "so.pen.herdr.remote"),
    ("CFBundleVersion", "202612061200"),
    ("CFBundleShortVersionString", "1.4"),
    ("CFBundleName", "SheprdRemote"),
    ("CFBundleDisplayName", "Sheprd"),
];

#[test]
fn an_ipa_names_its_app_from_its_info_plist_stored_or_deflated() {
    for deflate in [false, true] {
        assert_eq!(
            read(&ipa(SHEPRD, deflate)).unwrap(),
            App {
                bundle: "so.pen.herdr.remote".into(),
                version: "1.4".into(),
                title: "Sheprd".into(),
                platform: Platform::Ios,
            }
        );
    }
}

#[test]
fn missing_names_fall_back_and_text_may_be_utf16() {
    let app = read(&ipa(
        &[
            ("CFBundleIdentifier", "so.pen.app"),
            ("CFBundleVersion", "7"),
            ("CFBundleName", "Café ☕"),
        ],
        true,
    ))
    .unwrap();
    assert_eq!((app.version.as_str(), app.title.as_str()), ("7", "Café ☕"));
    let app = read(&ipa(
        &[
            ("CFBundleIdentifier", "so.pen.app"),
            ("CFBundleVersion", "7"),
        ],
        false,
    ))
    .unwrap();
    assert_eq!(app.title, "so.pen.app");
}

#[test]
fn an_xml_info_plist_reads_the_same() {
    let plist = br#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key>
  <string>so.pen.app</string>
  <key>CFBundleShortVersionString</key> <string>2.0</string>
  <key>CFBundleDisplayName</key><string>A &amp; B</string>
</dict></plist>"#;
    let app = read(&zip(&[("Payload/A.app/Info.plist", plist, true)])).unwrap();
    assert_eq!(
        app,
        App {
            bundle: "so.pen.app".into(),
            version: "2.0".into(),
            title: "A & B".into(),
            platform: Platform::Ios,
        }
    );
}

#[test]
fn what_is_not_an_installable_app_is_refused() {
    // Not a ZIP; a ZIP without an app; an app without a bundle id; one
    // whose bundle id iOS would not take.
    assert!(read(b"not a zip at all").is_err());
    assert!(read(&zip(&[("README.md", b"hello", false)])).is_err());
    assert!(read(&zip(&[("Payload/.app/Info.plist", &bplist(SHEPRD), false)])).is_err());
    assert!(read(&ipa(&[("CFBundleVersion", "1")], false)).is_err());
    assert!(
        read(&ipa(
            &[("CFBundleIdentifier", "a/b"), ("CFBundleVersion", "1")],
            false
        ))
        .is_err()
    );
    // A damaged property list reads as nothing, not a crash.
    let mut plist = bplist(SHEPRD);
    let len = plist.len();
    plist[len - 9] = 0xff;
    assert!(read(&zip(&[("Payload/A.app/Info.plist", &plist, false)])).is_err());
    assert!(read(&zip(&[("Payload/A.app/Info.plist", b"bplist00", false)])).is_err());
}

#[test]
fn a_dictionary_claiming_more_entries_than_its_bytes_hold_reads_as_nothing_at_once() {
    let mut plist = bplist(&[("CFBundleIdentifier", "so.pen.app")]);
    // The top object is the dictionary right after the header: claim
    // 2^62 entries with a 15-nibble length and an 8-byte integer after it.
    let claimed = [0xdf, 0x13, 0x40, 0, 0, 0, 0, 0, 0, 0];
    plist.splice(8..9, claimed);
    let table = u64::from_be_bytes(plist[plist.len() - 8..].try_into().unwrap());
    let len = plist.len();
    plist[len - 8..].copy_from_slice(&(table + 9).to_be_bytes());
    let started = std::time::Instant::now();
    assert_eq!(string(&plist, "CFBundleIdentifier"), None);
    assert!(started.elapsed() < std::time::Duration::from_secs(1));
}

#[test]
fn only_the_main_apps_plist_and_small_loose_icon_supply_native_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("renamed.ipa");
    let plist = br#"<plist><dict>
        <key>Settings</key><dict>
          <key>SheprdInstallVerification</key><string>1</string>
          <key>CFBundleVersion</key><string>2</string>
        </dict>
        <!-- <key>SheprdInstallVerification</key><string>1</string> -->
        <key>CFBundleIdentifier</key><string>org.example.read</string>
        <key>CFBundleVersion</key><string>123</string>
        <key>CFBundleShortVersionString</key><string>2.1</string>
    </dict></plist>"#;
    let png = b"\x89PNG\r\n\x1a\n";
    for (icon, expected) in [
        (png.as_slice(), Some(STANDARD.encode(png))),
        (b"oops".as_slice(), None),
        ([0; 100_000].as_slice(), None),
    ] {
        let bytes = zip(&[
            ("Payload/A.app/Info.plist", plist, false),
            ("Payload/Other.app/Icon.png", png, true),
            ("Payload/A.app/AppIcon60x60@2x.png", icon, true),
        ]);
        std::fs::write(&path, bytes).unwrap();
        let (_, details) = app(&path).unwrap();
        assert_eq!(details.build.as_deref(), Some("123"));
        assert!(!details.verification);
        assert_eq!(details.icon, expected);
    }
}

#[test]
fn a_fallback_manifest_version_cannot_verify_a_build() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Reader-99.ipa");
    for field in ["CFBundleVersion", "CFBundleShortVersionString"] {
        let bytes = ipa(
            &[("CFBundleIdentifier", "org.example.read"), (field, "42")],
            true,
        );
        std::fs::write(&path, bytes).unwrap();
        let (app, details) = app(&path).unwrap();
        assert_eq!(app.version, "42");
        assert_eq!(details.build, None);
        assert_eq!(details.icon, None);
    }
}
