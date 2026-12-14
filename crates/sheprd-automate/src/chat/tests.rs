use super::*;
use sheprd_chat_protocol::{PullRequest, PullRequestAction, Queued, Transcript, Turn};
use std::{
    os::unix::net::UnixStream,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

fn spawn_mock_chat(
    initial_status: Status,
    complete_turn: bool,
    prs: Vec<(&'static str, u64)>,
) -> (UnixStream, thread::JoinHandle<Vec<Command>>) {
    let (client, mut server) = UnixStream::pair().unwrap();
    let handle = thread::spawn(move || {
        let mut received = Vec::new();
        let hello: ClientMessage = read_frame(&mut server).unwrap().unwrap();
        assert!(matches!(hello, ClientMessage::Hello { .. }));
        write_frame(
            &mut server,
            &ServerMessage::Welcome {
                agent: "claude".into(),
                pane: Some("p1".into()),
                version: VERSION,
            },
        )
        .unwrap();
        let mut transcript = Transcript::new("Claude");
        transcript.session = Some(sheprd_chat_protocol::SessionInfo {
            restored_entries: Default::default(),
            id: "test".into(),
            title: None,
            cwd: None,
            continued: None,
            can_steer: false,
        });
        transcript.status = initial_status;
        transcript.pull_requests = prs
            .into_iter()
            .filter_map(|(repo, number)| {
                PullRequest::new(repo, number, vec![PullRequestAction::Pushed])
            })
            // One it only read, which is never the agent's own.
            .chain(PullRequest::new(
                "org/app",
                7,
                vec![PullRequestAction::Viewed],
            ))
            .collect();
        let cursor = sheprd_chat_protocol::Cursor::new_epoch();
        write_frame(
            &mut server,
            &ServerMessage::Snapshot {
                cursor,
                transcript: Box::new(transcript),
            },
        )
        .unwrap();
        if let Ok(Some(ClientMessage::Command { id, command })) = read_frame(&mut server) {
            received.push(command);
            write_frame(&mut server, &ServerMessage::Ack { id, rejected: None }).unwrap();
            if complete_turn {
                write_frame(
                    &mut server,
                    &ServerMessage::Change {
                        cursor,
                        change: Change::Status {
                            status: Status::Working,
                        },
                    },
                )
                .unwrap();
                write_frame(
                    &mut server,
                    &ServerMessage::Change {
                        cursor,
                        change: Change::Status {
                            status: Status::Idle,
                        },
                    },
                )
                .unwrap();
            }
        }
        received
    });
    (client, handle)
}

#[test]
fn inspect_reads_status_and_tracked_pull_requests_with_repo() {
    let (client, handle) = spawn_mock_chat(
        Status::Idle,
        false,
        vec![("org/app", 42), ("other/repo", 99)],
    );
    let stop = Arc::new(AtomicBool::new(false));
    let until = Until {
        deadline: Instant::now() + Duration::from_secs(5),
        stop: &stop,
    };
    let (stream, state) = handshake_stream(client, "test", until).unwrap();
    drop(stream);
    assert!(state.is_idle());
    assert_eq!(
        state.pull_requests,
        vec![("org/app".to_owned(), 42), ("other/repo".to_owned(), 99)]
    );
    let _ = handle.join();
}

#[test]
fn send_prompt_respects_idle_only_and_waits_for_turn_completion() {
    let stop = Arc::new(AtomicBool::new(false));
    let until = Until {
        deadline: Instant::now() + Duration::from_secs(5),
        stop: &stop,
    };

    let (busy_client, busy_handle) = spawn_mock_chat(Status::Working, false, vec![]);
    let (busy_stream, busy_state) = handshake_stream(busy_client, "busy", until).unwrap();
    let err =
        send_prompt_over(busy_stream, busy_state, "busy", "hi", true, false, until).unwrap_err();
    assert!(matches!(err, Error::Busy), "{err:?}");
    let _ = busy_handle.join();

    let (idle_client, idle_handle) = spawn_mock_chat(Status::Idle, true, vec![("org/app", 7)]);
    let (idle_stream, idle_state) = handshake_stream(idle_client, "idle", until).unwrap();
    send_prompt_over(
        idle_stream,
        idle_state,
        "idle",
        "Make greptile 5/5",
        true,
        true,
        until,
    )
    .unwrap();
    let prompts = idle_handle.join().unwrap();
    assert!(
        matches!(prompts.as_slice(), [Command::Prompt { text, .. }] if text == "Make greptile 5/5")
    );
    assert!(!stop.load(Ordering::Relaxed));
}

#[test]
fn wait_on_busy_chat_waits_for_queued_prompts_own_turn() {
    let (client, mut server) = UnixStream::pair().unwrap();
    let second_turn_sent = Arc::new(AtomicBool::new(false));
    let marker = second_turn_sent.clone();
    let handle = thread::spawn(move || {
        let _: ClientMessage = read_frame(&mut server).unwrap().unwrap();
        write_frame(
            &mut server,
            &ServerMessage::Welcome {
                agent: "claude".into(),
                pane: Some("p1".into()),
                version: VERSION,
            },
        )
        .unwrap();
        let mut transcript = Transcript::new("Claude");
        transcript.status = Status::Working;
        let cursor = sheprd_chat_protocol::Cursor::new_epoch();
        write_frame(
            &mut server,
            &ServerMessage::Snapshot {
                cursor,
                transcript: Box::new(transcript),
            },
        )
        .unwrap();
        let ClientMessage::Command {
            id,
            command: Command::Prompt { text, .. },
        } = read_frame(&mut server).unwrap().unwrap()
        else {
            panic!("expected prompt command");
        };
        write_frame(&mut server, &ServerMessage::Ack { id, rejected: None }).unwrap();
        // Prompt is queued behind the currently running turn.
        write_frame(
            &mut server,
            &ServerMessage::Change {
                cursor,
                change: Change::Queue {
                    queued: vec![Queued {
                        edit_token: None,
                        attachments: Vec::new(),
                        guest: None,
                        held: false,
                        id,
                        steered: false,
                        text,
                    }],
                },
            },
        )
        .unwrap();
        // Old turn ends — client must NOT return yet!
        write_frame(
            &mut server,
            &ServerMessage::Change {
                cursor,
                change: Change::Turn { turn: None },
            },
        )
        .unwrap();
        write_frame(
            &mut server,
            &ServerMessage::Change {
                cursor,
                change: Change::Status {
                    status: Status::Idle,
                },
            },
        )
        .unwrap();
        thread::sleep(Duration::from_millis(40));
        // Now our prompt is dequeued and runs its own turn.
        marker.store(true, Ordering::Release);
        write_frame(
            &mut server,
            &ServerMessage::Change {
                cursor,
                change: Change::Queue { queued: Vec::new() },
            },
        )
        .unwrap();
        write_frame(
            &mut server,
            &ServerMessage::Change {
                cursor,
                change: Change::Turn {
                    turn: Some(Turn { started_ms: 1 }),
                },
            },
        )
        .unwrap();
        write_frame(
            &mut server,
            &ServerMessage::Change {
                cursor,
                change: Change::Status {
                    status: Status::Working,
                },
            },
        )
        .unwrap();
        write_frame(
            &mut server,
            &ServerMessage::Change {
                cursor,
                change: Change::Turn { turn: None },
            },
        )
        .unwrap();
        // The client may finish and drop its socket as soon as `Turn { turn: None }` arrives.
        match write_frame(
            &mut server,
            &ServerMessage::Change {
                cursor,
                change: Change::Status {
                    status: Status::Idle,
                },
            },
        ) {
            Ok(()) => {}
            Err(sheprd_chat_protocol::Error::Io(err))
                if matches!(
                    err.kind(),
                    io::ErrorKind::BrokenPipe | io::ErrorKind::ConnectionReset
                ) => {}
            Err(err) => panic!("unexpected server write error: {err}"),
        }
    });

    let stop = Arc::new(AtomicBool::new(false));
    let until = Until {
        deadline: Instant::now() + Duration::from_secs(5),
        stop: &stop,
    };
    let (stream, state) = handshake_stream(client, "queued", until).unwrap();
    send_prompt_over(stream, state, "queued", "follow up", false, true, until).unwrap();
    assert!(
        second_turn_sent.load(Ordering::Acquire),
        "returned when the previous turn ended instead of waiting for our queued prompt"
    );
    handle.join().unwrap();
}

#[test]
fn an_exited_chat_takes_a_prompt_only_when_it_restarts() {
    let stop = Arc::new(AtomicBool::new(false));
    let until = Until {
        deadline: Instant::now() + Duration::from_secs(5),
        stop: &stop,
    };
    let exited = |restarts| Status::Exited {
        message: "Pi exited with status 143.".to_owned(),
        restarts,
    };

    let (closed_client, closed_handle) = spawn_mock_chat(exited(false), false, vec![]);
    let (stream, state) = handshake_stream(closed_client, "closed", until).unwrap();
    let err = send_prompt_over(stream, state, "closed", "hi", false, false, until).unwrap_err();
    assert!(matches!(err, Error::Closed { .. }), "{err:?}");
    let _ = closed_handle.join();

    let (client, handle) = spawn_mock_chat(exited(true), false, vec![]);
    let (stream, state) = handshake_stream(client, "restarts", until).unwrap();
    // Only an idle chat takes an idle-only prompt.
    let (busy_client, busy_handle) = spawn_mock_chat(exited(true), false, vec![]);
    let (busy_stream, busy_state) = handshake_stream(busy_client, "busy", until).unwrap();
    let err =
        send_prompt_over(busy_stream, busy_state, "busy", "hi", true, false, until).unwrap_err();
    assert!(matches!(err, Error::Busy), "{err:?}");
    let _ = busy_handle.join();
    send_prompt_over(stream, state, "restarts", "keep going", false, false, until).unwrap();
    assert!(
        matches!(handle.join().unwrap().as_slice(), [Command::Prompt { text, .. }] if text == "keep going")
    );
}

#[test]
fn bound_delivery_checks_identity_and_queue_on_the_sending_connection() {
    let endpoint = EndpointId::random();
    let stop = AtomicBool::new(false);
    let until = Until {
        deadline: Instant::now() + Duration::from_secs(5),
        stop: &stop,
    };
    for (changed, queued, working, watch, delivered) in [
        (true, false, false, true, false),
        (false, true, false, true, false),
        (false, false, true, true, false),
        (false, false, true, false, true),
        (false, false, false, true, true),
    ] {
        let (client, handle) = spawn_mock_chat(
            if working {
                Status::Working
            } else {
                Status::Idle
            },
            false,
            vec![],
        );
        let (stream, mut state) = handshake_stream(client, endpoint.as_str(), until).unwrap();
        state.queued = queued;
        let key = if changed {
            "another".to_owned()
        } else {
            state.binding.clone().unwrap()
        };
        let answer = send_bound_over(
            (stream, state),
            &endpoint,
            &key,
            "Synthetic update",
            watch,
            until,
        );
        assert_eq!(answer.is_ok(), delivered);
        let commands = handle.join().unwrap();
        if delivered {
            assert_eq!(
                commands,
                vec![Command::BoundPrompt {
                    endpoint: endpoint.clone(),
                    key,
                    text: "Synthetic update".into(),
                    idle_only: watch,
                }]
            );
        } else {
            assert!(commands.is_empty());
        }
    }
}
