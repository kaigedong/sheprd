use super::*;

fn on(route: Route) -> Target {
    Target {
        existing: None,
        endpoint: EndpointId::random(),
        pane_id: "p_1".into(),
        route,
        surface: Surface::Herdr,
    }
}

#[gpui::test]
fn a_chat_on_another_machine_says_it_is_typed_from_elsewhere(cx: &mut gpui::TestAppContext) {
    use sheprd_chat_protocol::{Device, Via};
    cx.update(|cx| {
        assert_eq!(on(Route::Local).origin(cx), TYPED_HERE);
        let ssh = on(Route::Ssh("devbox".into())).origin(cx);
        assert_eq!((ssh.device, ssh.via), (Device::Desktop, Via::Remote));
        assert!(!ssh.opens_paths());
    });
}
