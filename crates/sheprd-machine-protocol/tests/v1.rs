#![allow(clippy::expect_used, clippy::unwrap_used)]
use base64::Engine as _;
use sheprd_machine_protocol::*;
use std::io::Cursor;

fn framed(body: &[u8]) -> Vec<u8> {
    let mut framed = u32::try_from(body.len()).unwrap().to_be_bytes().to_vec();
    framed.extend_from_slice(body);
    framed
}

/// Reserve space for the outgoing frame immediately before the incoming one.
/// A short or long write leaves the cursor at the wrong reply boundary.
fn exchange_json(request: &Request, auth: Option<&str>, expected: serde_json::Value) {
    let size = serde_json::to_vec(&expected).unwrap().len();
    let mut bytes = vec![0; 4 + size];
    bytes.extend_from_slice(&framed(br#"{"ok":true}"#));
    let mut stream = Cursor::new(bytes);
    let reply = match auth {
        None => exchange(&mut stream, request),
        Some(_) => exchange_with_auth(&mut stream, request, auth),
    }
    .unwrap();
    assert_eq!(reply, br#"{"ok":true}"#);
    let sent = stream.into_inner();
    assert_eq!(
        u32::from_be_bytes(sent[..4].try_into().unwrap()) as usize,
        size
    );
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&sent[4..4 + size]).unwrap(),
        expected
    );
}

#[test]
fn a_request_is_framed_json_and_its_reply_is_read_whole() {
    exchange_json(
        &Request::Type { text: "hi".into() },
        None,
        serde_json::json!({"op": "type", "text": "hi"}),
    );
}

#[test]
fn exchange_with_auth_attaches_token_field() {
    exchange_json(
        &Request::Hello,
        Some("test-token"),
        serde_json::json!({"op": "hello", "auth": "test-token"}),
    );
}

#[test]
fn requests_are_spelled_as_the_agent_reads_them() {
    let cases = [
        (Request::Screenshot, serde_json::json!({"op": "screenshot"})),
        (
            Request::Stream {
                width: 800,
                quality: 70,
                max_fps: 30,
            },
            serde_json::json!({"op":"stream","width":800,"quality":70,"max_fps":30}),
        ),
        (
            Request::Frame {
                width: 800,
                quality: 70,
                since: None,
            },
            serde_json::json!({"op":"frame","width":800,"quality":70}),
        ),
        (Request::Hello, serde_json::json!({"op": "hello"})),
        (
            Request::Exec {
                argv: vec!["ls".into()],
                cwd: None,
                timeout_ms: 1000,
            },
            serde_json::json!({"op": "exec", "argv": ["ls"], "timeout_ms": 1000}),
        ),
        (
            Request::Click {
                x: 1,
                y: 2,
                button: MachineButton::Right,
                count: 2,
            },
            serde_json::json!({"op": "click", "x": 1, "y": 2, "button": "right", "count": 2}),
        ),
        (
            Request::Key {
                key: "q".into(),
                modifiers: vec![MachineModifier::Cmd, MachineModifier::Option],
            },
            serde_json::json!({"op": "key", "key": "q", "modifiers": ["cmd", "option"]}),
        ),
    ];
    for (request, wire) in cases {
        assert_eq!(serde_json::to_value(&request).unwrap(), wire);
    }
}

#[test]
fn a_reply_past_the_limit_is_refused_before_it_is_read() {
    let prefix = u32::try_from(MAX_REPLY + 1).unwrap().to_be_bytes();
    let error = read_reply(Cursor::new(prefix.to_vec())).unwrap_err();
    assert!(matches!(error, Error::TooLarge(_)), "{error:?}");
}

#[test]
fn a_cut_reply_is_lost_not_parsed() {
    let mut cut = framed(br#"{"ok":true}"#);
    cut.truncate(8);
    let error = read_reply(Cursor::new(cut)).unwrap_err();
    assert!(matches!(error, Error::Io(_)), "{error:?}");
}

#[test]
fn a_refusal_says_why() {
    let body = br#"{"ok":false,"error":"accessibility","message":"allow it"}"#;
    let error = parse::<Done>(body).unwrap_err();
    assert!(
        matches!(
            &error,
            Error::Refused {
                refusal: Refusal::Accessibility,
                message,
            } if message == "allow it"
        ),
        "{error:?}"
    );
}

#[test]
fn an_unknown_refusal_is_unreadable() {
    let error = parse::<Done>(br#"{"ok":false,"error":"tired"}"#).unwrap_err();
    assert!(matches!(error, Error::Reply(_)), "{error:?}");
}

#[test]
fn a_command_that_a_signal_ended_has_no_status() {
    let body = br#"{"ok":true,"stdout":"","stderr":"","truncated":false,"timed_out":true}"#;
    let exec: Exec = parse(body).unwrap();
    assert_eq!(exec.status, None);
    assert!(exec.timed_out);
}

#[test]
fn hello_reads_the_screen_and_permissions() {
    let body = br#"{"ok":true,"version":1,"width":2560,"height":1600,"scale":2,
        "accessibility":true,"screen_recording":false}"#;
    let hello: Hello = parse(body).unwrap();
    assert_eq!((hello.width, hello.height), (2560, 1600));
    assert!(hello.accessibility && !hello.screen_recording);
}

#[test]
fn output_keeps_its_end_and_whole_characters() {
    let mut exec: Exec = parse(
        r#"{"ok":true,"stdout":"abcdef","stderr":"aéb","truncated":false,"timed_out":false}"#
            .as_bytes(),
    )
    .unwrap();
    exec.limit_output(3, 2);
    assert_eq!(exec.stdout, "def");
    assert_eq!(exec.stderr, "b");
    assert!(exec.truncated);
    exec.limit_output(10, 10);
    assert!(exec.truncated);
}

#[test]
fn a_png_header_gives_its_size() {
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    png.extend_from_slice(&2528_u32.to_be_bytes());
    png.extend_from_slice(&1706_u32.to_be_bytes());
    png.extend_from_slice(b"rest of the image");
    assert_eq!(png_size(&png), Some((2528, 1706)));
}

#[test]
fn bytes_that_are_not_a_png_have_no_size() {
    // The guest is not trusted with what lands at the caller's path.
    assert_eq!(png_size(b"#!/bin/sh\nrm -rf ~\n and some more bytes"), None);
    assert_eq!(png_size(b"\x89PNG\r\n\x1a\n"), None);
    let mut wrong_chunk = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIDAT".to_vec();
    wrong_chunk.extend_from_slice(&[0; 8]);
    assert_eq!(png_size(&wrong_chunk), None);
}

#[test]
fn legacy_macos_hello_derives_common_capabilities() {
    let body = br#"{"ok":true,"version":1,"width":2560,"height":1600,"scale":2,
        "accessibility":false,"screen_recording":true}"#;
    let hello: Hello = parse(body).unwrap();
    assert_eq!(hello.capabilities, None);
    assert_eq!(
        hello.effective_capabilities(),
        AgentCapabilities {
            exec: true,
            screenshot: true,
            pointer: false,
            keyboard: false,
            text: false,
            desktop_ready: true,
        }
    );
}

#[test]
fn linux_hello_parses_explicit_capabilities_without_macos_permission_flags() {
    let body = br#"{"ok":true,"version":1,"width":1280,"height":800,"scale":1,
        "capabilities":{"exec":true,"screenshot":true,"pointer":true,"keyboard":true,"text":true,"desktop_ready":true}}"#;
    let hello: Hello = parse(body).unwrap();
    assert_eq!(
        hello.effective_capabilities(),
        AgentCapabilities {
            exec: true,
            screenshot: true,
            pointer: true,
            keyboard: true,
            text: true,
            desktop_ready: true,
        }
    );
}

#[test]
fn linux_not_ready_and_unsupported_refusals_parse_distinctly() {
    let not_ready = br#"{"ok":false,"error":"not_ready","message":"Wayland session starting"}"#;
    let err = parse::<Done>(not_ready).unwrap_err();
    assert!(matches!(
        err,
        Error::Refused {
            refusal: Refusal::NotReady,
            ref message,
        } if message == "Wayland session starting"
    ));

    let unsupported = br#"{"ok":false,"error":"unsupported","message":"grim not installed"}"#;
    let err = parse::<Done>(unsupported).unwrap_err();
    assert!(matches!(
        err,
        Error::Refused {
            refusal: Refusal::Unsupported,
            ref message,
        } if message == "grim not installed"
    ));
}

#[test]
fn png_size_rejects_zero_and_oversized_dimensions() {
    let make = |w: u32, h: u32| {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        png.extend_from_slice(&w.to_be_bytes());
        png.extend_from_slice(&h.to_be_bytes());
        png
    };
    assert_eq!(png_size(&make(0, 800)), None);
    assert_eq!(png_size(&make(1280, 0)), None);
    assert_eq!(png_size(&make(20_000, 800)), None);
    assert_eq!(png_size(&make(1280, 800)), Some((1280, 800)));
}

#[test]
fn hello_permissions_accepts_legacy_macos_and_capability_agents() {
    let legacy = Hello {
        version: 1,
        width: 1920,
        height: 1080,
        scale: 2.0,
        accessibility: true,
        screen_recording: false,
        capabilities: None,
    };
    assert_eq!(legacy.permissions(), (true, false));

    let capability_ready = Hello {
        version: 2,
        width: 1280,
        height: 800,
        scale: 1.0,
        accessibility: false,
        screen_recording: false,
        capabilities: Some(AgentCapabilities {
            exec: true,
            screenshot: true,
            pointer: true,
            keyboard: true,
            text: true,
            desktop_ready: true,
        }),
    };
    assert_eq!(capability_ready.permissions(), (true, true));

    let capability_not_ready = Hello {
        capabilities: Some(AgentCapabilities {
            exec: true,
            screenshot: true,
            pointer: true,
            keyboard: true,
            text: true,
            desktop_ready: false,
        }),
        ..capability_ready
    };
    assert_eq!(capability_not_ready.permissions(), (false, false));
}

#[test]
fn only_a_positive_object_envelope_can_succeed() {
    for raw in [
        r#"{}"#,
        r#"{"ok":false}"#,
        r#"{"ok":null}"#,
        r#"{"ok":"true"}"#,
        r#"[true,null,null]"#,
        r#"{"ok":true,"error":"unknown"}"#,
    ] {
        assert!(parse::<serde_json::Value>(raw.as_bytes()).is_err(), "{raw}");
        assert!(
            parse_value::<serde_json::Value>(serde_json::from_str(raw).unwrap()).is_err(),
            "{raw}"
        );
    }
    let refusal = serde_json::json!({"ok":false, "error":"screen_recording","message":"denied"});
    assert!(
        matches!(parse_value::<Picture>(refusal), Err(Error::Refused { refusal: Refusal::ScreenRecording, message }) if message == "denied")
    );
}

#[test]
fn parsed_gateway_replies_reuse_the_picture_string() {
    let mut header = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    header.extend_from_slice(&16384u32.to_be_bytes());
    header.extend_from_slice(&1u32.to_be_bytes());
    let encoded = base64::engine::general_purpose::STANDARD.encode(&header);
    let value = serde_json::json!({"ok":true, "width":16384, "height":1,"png":encoded});
    let ptr = value["png"].as_str().unwrap().as_ptr();
    let mut picture: Picture = parse_value(value).unwrap();
    assert_eq!(ptr, picture.png.as_ptr());
    assert_eq!(picture.decode_png().unwrap(), header);
    picture.width = 1;
    assert!(matches!(picture.decode_png(), Err(Error::NotPng)));
    picture.png = "!".into();
    assert!(matches!(picture.decode_png(), Err(Error::Picture(_))));
    for offset in [0, 8, 11, 12] {
        let mut invalid = header.clone();
        invalid[offset] ^= 1;
        assert_eq!(png_size(&invalid), None);
    }
    assert_eq!(png_size(&header[..23]), None);
}

#[test]
fn gateway_and_raw_hello_have_the_same_permissions() {
    let raw =
        br#" {"ok":true,"version":1,"width":1280,"height":720,"scale":1,"screen_recording":true}"#;
    let hello: Hello = parse_value(serde_json::from_slice(raw).unwrap()).unwrap();
    assert_eq!(hello, parse(raw).unwrap());
    assert_eq!(hello.permissions(), (false, true));
}

#[test]
fn unchanged_frames_and_legacy_stream_handshakes_have_no_payload() {
    let frame: FrameReply = parse(br#"{"ok":true,"width":800,"height":600,"hash":"abc"}"#).unwrap();
    assert_eq!(frame.hash, "abc");
    assert!(frame.jpeg.is_none());
    let handshake: StreamReply = parse(br#"{"ok":true,"width":800,"height":600}"#).unwrap();
    assert!(!handshake.stream);
    let active: StreamReply =
        parse_value(serde_json::json!({"ok":true,"stream":true,"width":800,"height":600})).unwrap();
    assert!(active.stream);
}

#[test]
fn a_cut_prefix_preserves_the_io_source() {
    use std::error::Error as _;
    let error = read_reply(&[0, 0, 0][..]).unwrap_err();
    let source = error
        .source()
        .unwrap()
        .downcast_ref::<std::io::Error>()
        .unwrap();
    assert_eq!(source.kind(), std::io::ErrorKind::UnexpectedEof);
}
