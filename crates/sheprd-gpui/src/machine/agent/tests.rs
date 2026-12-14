#![allow(clippy::expect_used, clippy::unwrap_used)]
use crate::machine::agent::*;
use std::io::Cursor;

mod waits;

#[test]
fn parse_frame_reply_rejects_oversized_jpeg_dimensions() {
    use image::{RgbImage, codecs::jpeg::JpegEncoder};

    let mut base = Vec::new();
    JpegEncoder::new_with_quality(&mut base, 50)
        .encode_image(&RgbImage::new(320, 200))
        .expect("encode base jpeg");
    let sof_pos = base
        .windows(2)
        .position(|w| w == [0xff, 0xc0])
        .expect("SOF0 marker");

    // Valid reply within bounds succeeds.
    let ok_json = serde_json::json!({
        "ok": true,
        "hash": "abc123",
        "width": 1280,
        "height": 800,
        "jpeg": base64::engine::general_purpose::STANDARD.encode(&base),
    })
    .to_string();
    assert!(parse_frame_reply(ok_json.as_bytes()).is_ok());

    // Crafted 8000x8000 JPEG is rejected before decoding pixels.
    let mut bomb = base.clone();
    bomb[sof_pos + 5..sof_pos + 7].copy_from_slice(&8000u16.to_be_bytes());
    bomb[sof_pos + 7..sof_pos + 9].copy_from_slice(&8000u16.to_be_bytes());
    let bomb_json = serde_json::json!({
        "ok": true,
        "hash": "bomb1",
        "width": 16000,
        "height": 16000,
        "jpeg": base64::engine::general_purpose::STANDARD.encode(&bomb),
    })
    .to_string();
    assert!(matches!(
        parse_frame_reply(bomb_json.as_bytes()),
        Err(wire::Error::NotPng)
    ));
}

fn screenshot_reply() -> Vec<u8> {
    let mut png = Cursor::new(Vec::new());
    image::RgbImage::new(80, 50)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    serde_json::to_vec(&serde_json::json!({
        "ok": true, "width": 80, "height": 50,
        "png": base64::engine::general_purpose::STANDARD.encode(png.into_inner()),
    }))
    .unwrap()
}

/// Each reply can be used only once. An unexpected request fails the test.
fn capture(
    cx: &mut gpui::TestAppContext,
    name: &Name,
    since: Option<String>,
    mut frame: Option<&'static [u8]>,
    mut screenshot: Option<Vec<u8>>,
) -> Task<Result<Frame>> {
    cx.update(|cx| {
        frame_with(
            name,
            Some(GuestOs::Linux),
            40,
            55,
            since,
            cx,
            move |_, request, _| {
                Task::ready(Ok(match request {
                    Request::Frame { .. } => {
                        frame.take().expect("unexpected frame request").to_vec()
                    }
                    Request::Screenshot => {
                        screenshot.take().expect("unexpected screenshot request")
                    }
                    _ => panic!("unexpected request"),
                }))
            },
        )
    })
}

#[gpui::test]
async fn grim_without_jpeg_uses_png_and_rechecks_later(cx: &mut gpui::TestAppContext) {
    let name = Name::try_from("no-jpeg".to_owned()).unwrap();
    let failed =
        br#"{"ok":false,"error":"failed","message":"frame capture failed: jpeg support disabled"}"#;
    let first = capture(cx, &name, None, Some(failed), Some(screenshot_reply()))
        .await
        .unwrap();
    assert_eq!((first.width, first.height), (80, 50));
    let jpeg =
        image::load_from_memory_with_format(first.jpeg.as_ref().unwrap(), image::ImageFormat::Jpeg)
            .unwrap();
    assert_eq!((jpeg.width(), jpeg.height()), (40, 25));

    let next = capture(
        cx,
        &name,
        Some(first.hash.clone()),
        None,
        Some(screenshot_reply()),
    )
    .await
    .unwrap();
    assert_eq!(next.hash, first.hash);
    assert!(next.jpeg.is_none());
    assert!(!use_screenshot(
        &name,
        Instant::now() + Duration::from_secs(61)
    ));
    reset_frame_capability(&name);
}

#[gpui::test]
async fn unknown_frame_op_uses_screenshots_until_restart(cx: &mut gpui::TestAppContext) {
    let name = Name::try_from("legacy".to_owned()).unwrap();
    let invalid = br#"{"ok":false,"error":"invalid","message":"unknown op"}"#;
    capture(cx, &name, None, Some(invalid), Some(screenshot_reply()))
        .await
        .unwrap();
    assert!(use_screenshot(
        &name,
        Instant::now() + Duration::from_secs(61)
    ));
    reset_frame_capability(&name);
    assert!(!use_screenshot(&name, Instant::now()));
}

#[gpui::test]
async fn unavailable_desktop_does_not_enable_fallback(cx: &mut gpui::TestAppContext) {
    let name = Name::try_from("booting".to_owned()).unwrap();
    let starting = br#"{"ok":false,"error":"not_ready"}"#;
    let error = capture(cx, &name, None, Some(starting), None)
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        Error::Protocol(wire::Error::Refused {
            refusal: Refusal::NotReady,
            ..
        })
    ));
    assert!(!use_screenshot(&name, Instant::now()));
}

#[gpui::test]
async fn invalid_screenshot_does_not_lock_the_viewer_into_png(cx: &mut gpui::TestAppContext) {
    let name = Name::try_from("bad-png".to_owned()).unwrap();
    let failed = br#"{"ok":false,"error":"failed"}"#;
    let bad_png = br#"{"ok":true,"width":80,"height":50,"png":"YWJj"}"#;
    let error = capture(cx, &name, None, Some(failed), Some(bad_png.to_vec()))
        .await
        .unwrap_err();
    assert!(matches!(error, Error::Protocol(wire::Error::NotPng)));

    let unchanged = br#"{"ok":true,"hash":"same","width":80,"height":50}"#;
    let next = capture(cx, &name, Some("same".into()), Some(unchanged), None)
        .await
        .unwrap();
    assert_eq!(next.hash, "same");
    assert!(next.jpeg.is_none());
}

#[gpui::test]
async fn macos_guest_frame_failure_is_preserved(cx: &mut gpui::TestAppContext) {
    let name = Name::try_from("mac-guest".to_owned()).unwrap();
    let result = cx
        .update(|cx| {
            frame_with(
                &name,
                Some(GuestOs::Macos),
                40,
                55,
                None,
                cx,
                |_, request, _| {
                    assert!(matches!(request, Request::Frame { .. }));
                    Task::ready(Ok(br#"{"ok":false,"error":"failed"}"#.to_vec()))
                },
            )
        })
        .await;
    assert!(matches!(
        result,
        Err(Error::Protocol(wire::Error::Refused {
            refusal: Refusal::Failed,
            ..
        }))
    ));
}
