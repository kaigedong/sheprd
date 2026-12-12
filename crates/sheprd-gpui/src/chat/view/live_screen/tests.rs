use super::{COMPACT_HEIGHT, LiveScreen, MIN_WIDTH, TALL_HEIGHT};

fn screen(frame_size: (u32, u32), tall: bool) -> LiveScreen<'static> {
    LiveScreen {
        selector: "screen",
        frame: None,
        frame_size,
        aspect: 1.5,
        tall,
        placeholder: "".into(),
        notice: None,
        action: None,
        ring: None,
    }
}

#[test]
fn the_width_follows_the_frame_once_there_is_one() {
    assert_eq!(screen((0, 0), false).width(), COMPACT_HEIGHT * 1.5);
    assert_eq!(screen((800, 400), false).width(), COMPACT_HEIGHT * 2.);
    assert_eq!(screen((800, 400), true).width(), TALL_HEIGHT * 2.);
    assert_eq!(screen((10, 4000), false).width(), MIN_WIDTH);
}
