use super::*;
use std::time::Duration;

/// Windows share one sound worker but reload their config separately, so a
/// window still holding an older volume must not keep writing it back over
/// the volume a newer load set.
#[gpui::test]
fn window_ticks_leave_a_newer_volume_alone(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    let (sound, volumes) = crate::sound::Service::recording_volume();
    let sound = std::rc::Rc::new(sound);
    view.update(cx, |view, _| {
        view.config.sound.volume = 30;
        view.use_sound(sound.clone());
    });
    sound.preview();
    assert_eq!(volumes.recv_timeout(Duration::from_secs(3)).unwrap(), 30);

    // Another window's load lands while this one's reloads are held back.
    sound.configure(crate::config::SoundConfig {
        volume: 80,
        ..Default::default()
    });
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            for _ in 0..3 {
                view.tick(window, cx);
            }
        });
    });
    sound.preview();
    assert_eq!(volumes.recv_timeout(Duration::from_secs(3)).unwrap(), 80);
}

#[gpui::test]
fn chat_cues_follow_mute_while_the_window_still_has_its_old_config(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    let sound = std::rc::Rc::new(crate::sound::Service::default());
    view.update(cx, |view, _| {
        view.use_sound(sound.clone());
        let original = view.config.sound;
        sound.configure(crate::config::SoundConfig {
            enabled: false,
            ..original
        });
        assert!(view.config.sound.enabled);
        assert_eq!(view.sound.cue_volume(), 0);
        sound.configure(crate::config::SoundConfig {
            volume: 27,
            ..original
        });
        assert_eq!(view.sound.cue_volume(), 27);
    });
}
