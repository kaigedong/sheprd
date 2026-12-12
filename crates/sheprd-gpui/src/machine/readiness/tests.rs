use super::*;
use sheprd_control_protocol::protocol::tabs::AgentCapabilities;

fn hello(desktop_ready: bool) -> agent::Hello {
    agent::Hello {
        version: 1,
        width: 1280,
        height: 800,
        scale: 1.0,
        accessibility: desktop_ready,
        screen_recording: desktop_ready,
        capabilities: Some(AgentCapabilities {
            exec: true,
            screenshot: desktop_ready,
            pointer: desktop_ready,
            keyboard: desktop_ready,
            text: desktop_ready,
            desktop_ready,
        }),
    }
}

#[test]
fn transitions_through_booting_configuring_and_ready() {
    assert_eq!(
        evaluate(&Status::Stopped, &Readiness::Booting, None),
        Readiness::NotRunning
    );
    assert_eq!(
        evaluate(&Status::Starting, &Readiness::NotRunning, None),
        Readiness::Booting
    );
    assert_eq!(
        evaluate(&Status::Running, &Readiness::Booting, None),
        Readiness::Booting
    );
    assert_eq!(
        evaluate(&Status::Running, &Readiness::Booting, Some(&hello(false))),
        Readiness::Configuring
    );
    assert_eq!(
        evaluate(
            &Status::Running,
            &Readiness::Configuring,
            Some(&hello(true))
        ),
        Readiness::Ready
    );
    // Transient unreachable poll after ready does not flicker back to Booting.
    assert_eq!(
        evaluate(&Status::Running, &Readiness::Ready, None),
        Readiness::Ready
    );
    assert_eq!(
        evaluate(&Status::Failed("boom".into()), &Readiness::Ready, None),
        Readiness::Failed("boom".into())
    );
}

#[gpui::test]
fn linux_guide_keeps_the_image_step_after_shutdown(cx: &mut gpui::TestAppContext) {
    use crate::machine::{guide, metadata::GuestOs};

    let name = Name("linux-ready".to_owned());
    cx.update(|cx| {
        guide::begin_for(&name, GuestOs::Linux, guide::Opening::Shown, cx);
        let step = || guide::shown(&name).map(|shown| shown.step);
        assert_eq!(step(), Some(guide::Step::SignIn));

        // The readiness watcher stops polling as soon as the desktop answers.
        // The machine can then stop so the user can save its image.
        WATCHES.with(|watches| {
            watches.borrow_mut().insert(
                name.clone(),
                Watch {
                    generation: 1,
                    state: Readiness::Ready,
                    marked_on_disk: true,
                },
            );
        });
        assert_eq!(status(&name), Status::Stopped);
        assert_eq!(step(), Some(guide::Step::Save));
        forget(&name);
        assert_eq!(step(), Some(guide::Step::SignIn));
        guide::forget(&name);
    });
}
