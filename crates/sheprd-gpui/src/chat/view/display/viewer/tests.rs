use super::{Chip, DisplayDescriptor, DisplayKind, StreamMode, aspect, details};

fn android(width: Option<u32>, height: Option<u32>) -> DisplayDescriptor {
    DisplayDescriptor {
        id: "android:emulator-5554".into(),
        kind: DisplayKind::AndroidDevice,
        label: "Pixel".into(),
        state: "device".into(),
        online: true,
        serial: Some("emulator-5554".into()),
        model: None,
        transport: None,
        width,
        height,
    }
}

#[test]
fn the_screen_takes_the_frames_shape_then_discoverys_then_a_phones() {
    let known = android(Some(1080), Some(2400));
    assert_eq!(aspect(&known), 1080. / 2400.);
    assert_eq!(aspect(&android(None, None)), 9. / 19.5);
}

#[test]
fn the_chip_says_whether_the_device_streams() {
    assert_eq!(
        Chip::of(StreamMode::Live, true, "device", false),
        Chip::Live
    );
    assert_eq!(
        Chip::of(StreamMode::Slow, true, "device", false),
        Chip::Live
    );
    assert_eq!(Chip::of(StreamMode::Live, true, "device", true), Chip::Idle);
    assert_eq!(
        Chip::of(StreamMode::Paused, true, "device", false),
        Chip::Paused
    );
    assert_eq!(
        Chip::of(StreamMode::Live, false, "unauthorized", false),
        Chip::Unauthorized
    );
    assert_eq!(
        Chip::of(StreamMode::Live, false, "offline", false),
        Chip::Offline
    );
    // Only a stream that runs gets the colored ring.
    assert!(Chip::Live.streaming() && Chip::Idle.streaming());
    assert!(!Chip::Paused.streaming() && !Chip::Offline.streaming());
}

#[test]
fn the_dock_names_the_frame_size_and_backend() {
    let adb = || Some("adb-raw".to_owned());
    // Fluent isolates the number; only the visible text matters here.
    let details = |mode, bytes, backend| -> String {
        details(mode, bytes, backend)
            .chars()
            .filter(|c| !matches!(c, '\u{2068}' | '\u{2069}'))
            .collect()
    };
    assert_eq!(
        details(StreamMode::Slow, 10 * 1024, adb()),
        "10 KB · adb-raw"
    );
    assert_eq!(details(StreamMode::Live, 0, adb()), "adb-raw");
    // A paused stream sends nothing, so its last size is left out.
    assert_eq!(details(StreamMode::Paused, 4096, adb()), "adb-raw");
    assert_eq!(details(StreamMode::Live, 1500, None), "2 KB");
}
