use super::*;

#[gpui::test]
fn a_brief_no_chat_takes_is_deleted(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    view.update(cx, |view, _| {
        view.chats.program = crate::chat::Program::Missing;
    });
    let brief = Brief::write("Fix the relay", None).unwrap();
    let file = brief.file.clone();
    let response = cx.cx.update(|cx| {
        start_new(
            &Caller::default(),
            Some("claude".into()),
            Destination::Tab(None),
            Some(brief),
            cx,
        )
        .answer(cx)
    });
    assert!(matches!(response, Response::Error { .. }), "{response:?}");
    cx.run_until_parked();
    assert!(!file.exists());
    // Nothing is left for the next start to carry.
    view.update(cx, |view, _| assert!(view.chats.brief.is_none()));
}

#[gpui::test]
fn a_brief_with_an_unknown_agent_is_deleted(cx: &mut gpui::TestAppContext) {
    let (_view, cx) = cx.add_window_view(fixture_window);
    let brief = Brief::write("Fix the relay", None).unwrap();
    let file = brief.file.clone();
    let response = cx.cx.update(|cx| {
        start_new(
            &Caller::default(),
            Some("cursor".into()),
            Destination::Tab(None),
            Some(brief),
            cx,
        )
        .answer(cx)
    });
    assert_eq!(code(&response), Some(ErrorCode::InvalidRequest));
    cx.run_until_parked();
    assert!(!file.exists());
}

#[gpui::test]
fn a_brief_is_only_answered_once_written(cx: &mut gpui::TestAppContext) {
    let (_view, cx) = cx.add_window_view(fixture_window);
    cx.cx.update(|cx| {
        let response = serve(
            call(ChatOp::New {
                agent: Some("claude".into()),
                pane: None,
                prompt: Some("Fix the relay".into()),
            }),
            cx,
        );
        assert_eq!(code(&response), Some(ErrorCode::Failed));
    });
}

#[test]
fn a_refused_brief_start_exits_as_unsupported() {
    assert_eq!(
        start_code(&crate::chat::StartError::BriefHost(
            sheprd_client::ConnectTarget::Local
        )),
        ErrorCode::Unsupported
    );
    assert_eq!(
        start_code(&crate::chat::StartError::BriefUnsupported),
        ErrorCode::Unsupported
    );
}

/// A start that would need its brief copied to another host, asked where
/// no copy can be made, is refused as unsupported and its brief deleted.
#[gpui::test]
fn a_brief_that_needs_a_copy_is_refused_where_none_is_made(cx: &mut gpui::TestAppContext) {
    let brief = Brief::write("Fix the relay", None).unwrap();
    let file = brief.file.clone();
    let host = sheprd_client::ConnectTarget::Ssh {
        target: "host".into(),
        session: "default".into(),
    };
    let response = cx.update(|cx| Started::Copy(Box::new((brief, host))).answer(cx));
    assert_eq!(code(&response), Some(ErrorCode::Unsupported));
    cx.run_until_parked();
    assert!(!file.exists());
}

/// A brief written, or copied, after its request was answered or gave up
/// is deleted rather than left for no chat.
#[gpui::test]
fn a_brief_no_request_waits_for_is_deleted(cx: &mut gpui::TestAppContext) {
    let brief = Brief::write("Fix the relay", None).unwrap();
    let file = brief.file.clone();
    cx.update(|cx| {
        let slot = brief_copy::Slot::default();
        slot.fill(async move { Ok(brief) }, cx);
    });
    cx.run_until_parked();
    assert!(gone(&file));
    // One still waited for is kept for its request.
    let brief = Brief::write("Fix the relay", None).unwrap();
    let file = brief.file.clone();
    let slot = brief_copy::Slot::default();
    cx.update(|cx| slot.fill(async move { Ok(brief) }, cx));
    cx.run_until_parked();
    let kept = slot.take().unwrap().unwrap();
    assert!(file.exists());
    kept.discard();
}

/// A brief that reached its slot, but whose request was answered or left
/// before claiming it, is deleted when the slot goes.
#[gpui::test]
fn a_stored_brief_no_request_claims_is_deleted(cx: &mut gpui::TestAppContext) {
    let brief = Brief::write("Fix the relay", None).unwrap();
    let file = brief.file.clone();
    let slot = brief_copy::Slot::default();
    cx.update(|cx| slot.fill(async move { Ok(brief) }, cx));
    cx.run_until_parked();
    assert!(file.exists(), "kept while its request may still claim it");
    drop(slot);
    assert!(gone(&file));
}

/// Whether `file` is deleted within a second, by the thread that deletes
/// an unclaimed brief.
fn gone(file: &std::path::Path) -> bool {
    (0..100).any(|_| {
        let gone = !file.exists();
        if !gone {
            std::thread::sleep(Duration::from_millis(10));
        }
        gone
    })
}

/// A brief the chat's host cannot take, including one that could not be
/// copied there, exits as unsupported (8); a local file that could not be
/// written fails.
#[test]
fn a_brief_that_cannot_reach_its_host_is_unsupported() {
    use crate::chat::brief::Error;
    for error in [
        Error::HostUnsupported,
        Error::Probe(std::io::ErrorKind::TimedOut.into()),
        Error::CopyPath,
    ] {
        assert_eq!(
            code(&brief_copy::refusal(&error)),
            Some(ErrorCode::Unsupported),
            "{error}"
        );
    }
    assert_eq!(
        code(&brief_copy::refusal(&Error::Write(
            std::io::ErrorKind::StorageFull.into()
        ))),
        Some(ErrorCode::Failed)
    );
}
