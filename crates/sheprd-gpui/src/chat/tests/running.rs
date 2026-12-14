//! What the agent left running is said on the working row in every layout,
//! even after the turn ends, opens into a table, and clears once it is done.

use super::{
    overlay::{attach_with, open, poll},
    *,
};
use crate::SheprdWindow;
use crate::config::ChatLayoutMode;
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, px};
use sheprd_chat_protocol::{Activity, ActivityKind, ActivityState, Change};
use sheprd_client::ConnectTarget;

fn shell(state: ActivityState) -> Activity {
    Activity {
        call_id: "toolu_bg".into(),
        detail: None,
        finished_ms: (state != ActivityState::Running).then_some(now_ms()),
        kind: ActivityKind::Shell,
        label: "npm run dev".into(),
        started_ms: now_ms().saturating_sub(65_000),
        state,
        stoppable: false,
    }
}

/// An idle chat whose background shell still runs.
fn idle_with_a_shell() -> ServerMessage {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = vec![agent(1, "The dev server runs in the background.")];
    transcript.activities = vec![shell(ActivityState::Running)];
    ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    }
}

#[gpui::test]
fn a_shell_still_running_after_the_turn_shows_in_every_layout(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, idle_with_a_shell(), cx);
    for &layout in ChatLayoutMode::ALL {
        view.update(cx, |view, cx| {
            view.set_chat_layout_with(layout, |_| Ok(()), cx)
        });
        poll(&view, &program, cx);
        let running = cx
            .debug_bounds("chat-running")
            .unwrap_or_else(|| panic!("{layout:?}"));
        let composer = cx.debug_bounds("chat-composer").unwrap();
        assert!(
            running.bottom() <= composer.top(),
            "{layout:?}: above the composer"
        );
        assert!(cx.debug_bounds("chat-working").is_none(), "{layout:?}");
    }
}

#[gpui::test]
fn the_row_opens_a_table_and_clears_once_everything_ended(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, idle_with_a_shell(), cx);
    // The rail lists the same work; the table stands in for it when hidden.
    view.update(cx, |view, _| {
        let pane = view.chats.panes().next().unwrap().target.pane_id.clone();
        if let Some(chat) = view.chats.pane_mut(&pane) {
            chat.rail = false;
        }
    });
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-running-table").is_none());
    let row = cx.debug_bounds("chat-running").unwrap();
    cx.simulate_click(row.center(), Modifiers::default());
    // Once it has grown all the way in: the time is read before the frame
    // is drawn, so the frame checked is one drawn after the growth ended.
    let opened = Instant::now();
    wait_until(|| {
        let grown = opened.elapsed() > crate::motion::ENTER * 2;
        poll(&view, &program, cx);
        grown && cx.debug_bounds("chat-running-row-0").is_some()
    });
    // The table pushes the row up rather than covering the conversation.
    let row = cx.debug_bounds("chat-running").unwrap();
    let table = cx.debug_bounds("chat-running-table").unwrap();
    let composer = cx.debug_bounds("chat-composer").unwrap();
    assert!(table.top() >= row.bottom() - px(1.), "under the row");
    assert!(
        table.bottom() <= composer.top() + px(1.),
        "above the composer"
    );

    send(
        &mut stream,
        &ServerMessage::Change {
            change: Change::Activity {
                activity: shell(ActivityState::Finished),
            },
            cursor: cursor(1, 1),
        },
    );
    wait_until(|| {
        poll(&view, &program, cx);
        cx.debug_bounds("chat-running").is_none()
    });
    assert!(cx.debug_bounds("chat-running-table").is_none());
}

/// The status the chat's agent row shows in the sidebar.
fn row_status(
    view: &Entity<SheprdWindow>,
    cx: &mut VisualTestContext,
) -> sheprd_client::protocol::AgentStatus {
    view.read_with(cx, |view, _| {
        let snapshot = view.live.snapshot.as_deref().unwrap();
        let agent = snapshot
            .agents
            .iter()
            .find(|agent| agent.pane_id == "w1:p1")
            .unwrap();
        view.listed_status(0, &crate::sidebar::Listed::Herdr1 { agent, snapshot })
    })
}

#[gpui::test]
fn the_agent_row_spins_while_a_shell_runs_after_the_turn(cx: &mut TestAppContext) {
    use sheprd_client::protocol::AgentStatus;
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    // The daemon hears the turn end: the pane is idle there throughout.
    view.update(cx, |view, _| {
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        snapshot.agents[0].agent_status = AgentStatus::Idle;
    });
    let program = Program::new();
    let mut stream = attach_with(&view, &program, idle_with_a_shell(), cx);
    poll(&view, &program, cx);
    assert_eq!(row_status(&view, cx), AgentStatus::Working);
    let blocks_cleanup = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| {
            view.chats.pane("w1:p1").unwrap().session.blocks_cleanup()
        })
    };
    assert!(blocks_cleanup(cx));

    send(
        &mut stream,
        &ServerMessage::Change {
            change: Change::Activity {
                activity: shell(ActivityState::Finished),
            },
            cursor: cursor(1, 1),
        },
    );
    wait_until(|| {
        poll(&view, &program, cx);
        row_status(&view, cx) == AgentStatus::Idle
    });
    assert!(!blocks_cleanup(cx));
    // Only the row's look moved: the daemon's status, which notifications
    // and waits follow, stayed idle.
    assert_eq!(
        view.read_with(cx, |view, _| view.live.agent_status("w1:p1")),
        Some(AgentStatus::Idle)
    );
}

/// What the chat's agent row, its tab, and its workspace show.
fn shown_statuses(
    view: &Entity<SheprdWindow>,
    cx: &mut VisualTestContext,
) -> [sheprd_client::protocol::AgentStatus; 3] {
    let row = row_status(view, cx);
    view.read_with(cx, |view, _| {
        let snapshot = view.live.snapshot.as_deref().unwrap();
        let tab = &snapshot.agents[0].tab_id;
        let tab = snapshot.tabs.iter().find(|t| t.tab_id == *tab).unwrap();
        let sessions = view.shown_sessions(0);
        let workspace = sessions.workspace(&snapshot.agents[0].workspace_id);
        [
            row,
            view.herdr_tab_status(snapshot, tab).0,
            workspace.unwrap().status,
        ]
    })
}

#[gpui::test]
fn the_row_its_tab_and_its_workspace_follow_the_chat_before_the_daemon(cx: &mut TestAppContext) {
    use sheprd_client::protocol::AgentStatus;
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    // The daemon's copy never moves: a report it lost.
    view.update(cx, |view, _| {
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        snapshot.agents[0].agent_status = AgentStatus::Idle;
        snapshot.agents[0].focused = true;
        let (tab, workspace) = (
            snapshot.agents[0].tab_id.clone(),
            snapshot.agents[0].workspace_id.clone(),
        );
        for shown in &mut snapshot.tabs {
            if shown.tab_id == tab {
                shown.agent_status = AgentStatus::Idle;
            }
        }
        for shown in &mut snapshot.workspaces {
            if shown.workspace_id == workspace {
                shown.agent_status = AgentStatus::Idle;
            }
        }
    });
    let program = Program::new();
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Working;
    let mut stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot {
            cursor: cursor(1, 0),
            transcript: Box::new(transcript),
        },
        cx,
    );
    assert_eq!(shown_statuses(&view, cx), [AgentStatus::Working; 3]);

    let statuses = [
        (
            Status::Failed {
                message: "no answer".into(),
                restarts: false,
            },
            AgentStatus::Blocked,
        ),
        (Status::Idle, AgentStatus::Idle),
    ];
    for (seq, (status, expected)) in (1..).zip(statuses) {
        send(
            &mut stream,
            &ServerMessage::Change {
                change: Change::Status { status },
                cursor: cursor(1, seq),
            },
        );
        wait_until(|| {
            poll(&view, &program, cx);
            shown_statuses(&view, cx) == [expected; 3]
        });
    }
    // What acts on the status, such as a wait, still follows the daemon.
    view.read_with(cx, |view, _| {
        assert_eq!(view.live.agent_status("w1:p1"), Some(AgentStatus::Idle));
    });

    // A chat this window lost says nothing more: the daemon's word stands.
    view.update(cx, |view, _| {
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        snapshot.agents[0].agent_status = AgentStatus::Blocked;
    });
    assert_eq!(row_status(&view, cx), AgentStatus::Idle);
    view.update(cx, |view, _| view.chats = Default::default());
    assert_eq!(row_status(&view, cx), AgentStatus::Blocked);
}

fn monitor(call_id: &str, state: ActivityState) -> Activity {
    Activity {
        call_id: call_id.into(),
        detail: None,
        finished_ms: (state != ActivityState::Running).then_some(now_ms()),
        kind: ActivityKind::Monitor,
        label: "gh pr checks --watch".into(),
        started_ms: now_ms().saturating_sub(5_000),
        state,
        stoppable: true,
    }
}

/// Polls chats and draws a normal (cached-sidebar) frame, without forcing a
/// full rebuild of the sidebar.
fn poll_cached(view: &Entity<SheprdWindow>, program: &Program, cx: &mut VisualTestContext) {
    let path = program.path.clone();
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.poll_chats_with(
                &mut |_, since, resend| crate::chat::link::Link::start(path.clone(), since, resend),
                window,
                cx,
            );
        });
        window.draw(cx).clear(cx);
    });
}

#[gpui::test]
fn the_cached_sidebar_refreshes_when_a_chats_running_monitors_change(cx: &mut TestAppContext) {
    use sheprd_client::protocol::AgentStatus;
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    view.update(cx, |view, cx| {
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        snapshot.workspaces[0].label = "herdr".into();
        snapshot.workspaces[0].agent_status = AgentStatus::Idle;
        snapshot.agents[0].agent_status = AgentStatus::Idle;
        cx.notify();
    });
    let sidebar = cx.update(|_, cx| view.read(cx).sidebar_view.clone());
    let renders = |cx: &mut VisualTestContext| cx.update(|_, cx| sidebar.read(cx).renders);

    let program = Program::new();
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = vec![agent(1, "Watching CI.")];
    transcript.activities = vec![monitor("toolu_mon_1", ActivityState::Running)];
    let mut stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot {
            cursor: cursor(1, 0),
            transcript: Box::new(transcript),
        },
        cx,
    );
    assert!(
        cx.debug_bounds("monitor-herdr").is_some(),
        "pulse shown initially"
    );
    // Let startup probes (`locate_chat_program`, `probe_chat_agents`) settle
    // so only chat updates below can touch the window.
    cx.run_until_parked();
    for _ in 0..2 {
        poll_cached(&view, &program, cx);
    }
    let settled = renders(cx);

    // An ordinary transcript update that leaves running monitors unchanged
    // must keep the sidebar cached.
    send(
        &mut stream,
        &ServerMessage::Change {
            change: Change::Append {
                id: EntryId(1),
                text: " Still watching.".into(),
            },
            cursor: cursor(1, 1),
        },
    );
    wait_until(|| {
        poll_cached(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats
                .pane("w1:p1")
                .is_some_and(|pane| pane.session.since() == Some(cursor(1, 1)))
        })
    });
    assert_eq!(renders(cx), settled, "ordinary chat update keeps cache");

    // When the monitor ends while the agent stays idle, the cached sidebar
    // must rebuild and clear the pulse without any other window notification.
    send(
        &mut stream,
        &ServerMessage::Change {
            change: Change::Activity {
                activity: monitor("toolu_mon_1", ActivityState::Finished),
            },
            cursor: cursor(1, 2),
        },
    );
    wait_until(|| {
        poll_cached(&view, &program, cx);
        renders(cx) > settled
    });
    let after_end = renders(cx);
    // Re-paint bounds so debug_bounds reflects the updated sidebar tree.
    cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(
        cx.debug_bounds("monitor-herdr").is_none(),
        "pulse cleared once monitor ended"
    );

    // Starting another monitor while idle must rebuild the cached sidebar
    // and show the pulse again.
    send(
        &mut stream,
        &ServerMessage::Change {
            change: Change::Activity {
                activity: monitor("toolu_mon_2", ActivityState::Running),
            },
            cursor: cursor(1, 3),
        },
    );
    wait_until(|| {
        poll_cached(&view, &program, cx);
        renders(cx) > after_end
    });
    assert!(
        cx.debug_bounds("monitor-herdr").is_some(),
        "pulse shown once new monitor started"
    );
}
