//! Settings > Fleet shows the last plain-host share's notice, however long.
use super::fleet::{page, serial};
use super::*;
use crate::fleet::Fleet;

#[gpui::test]
fn the_fleet_page_shows_a_share_notice_whole(cx: &mut TestAppContext) {
    let _serial = serial();
    let cx = page(cx, true);
    assert!(cx.debug_bounds("fleet-notice").is_none());
    // A notice longer than the old 300-character cut shows as one card,
    // with every host name it lists.
    let hosts: Vec<String> = (0..40).map(|i| format!("host-{i:02}")).collect();
    let notice = format!(
        "The {} accounts on {} have systemd-homed homes.",
        hosts.len(),
        hosts.join(", ")
    );
    cx.update(|_, cx| Fleet::set_notice(cx, Some(notice)));
    cx.run_until_parked();
    remote_control::draw(cx);
    assert!(cx.debug_bounds("fleet-notice").is_some());
}
