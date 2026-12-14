use super::*;

#[test]
fn signing_in_comes_first_and_the_user_says_when() {
    assert_eq!(Step::of(false, None, false), Step::SignIn);
    assert_eq!(Step::of(true, None, false), Step::Install);
}

#[test]
fn the_agents_answer_settles_the_permissions_in_order() {
    assert_eq!(
        Step::of(true, Some((false, false)), false),
        Step::Accessibility
    );
    assert_eq!(
        Step::of(true, Some((false, true)), false),
        Step::Accessibility
    );
    assert_eq!(
        Step::of(true, Some((true, false)), false),
        Step::ScreenRecording
    );
    assert_eq!(Step::of(true, Some((true, true)), false), Step::Save);
}

#[test]
fn an_image_kept_ends_the_guide() {
    assert_eq!(Step::of(true, Some((true, true)), true), Step::Ready);
}

#[test]
fn the_listed_steps_come_in_order_and_ready_is_past_them() {
    for guest_os in [
        GuestOs::Macos,
        GuestOs::Linux,
        GuestOs::Windows,
        GuestOs::Custom,
    ] {
        let listed = Step::listed(guest_os);
        assert!(listed.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(listed.iter().all(|step| *step < Step::Ready));
    }
    assert_eq!(Step::listed(GuestOs::Macos).len(), 5);
    for guest_os in [GuestOs::Linux, GuestOs::Windows, GuestOs::Custom] {
        let listed = Step::listed(guest_os);
        assert_eq!(listed, &[Step::SignIn, Step::Install, Step::Save]);
    }
}

#[test]
fn non_macos_guests_skip_macos_permission_steps() {
    for guest_os in [GuestOs::Linux, GuestOs::Windows, GuestOs::Custom] {
        assert_eq!(Step::of_for(guest_os, false, None, false), Step::SignIn);
        assert_eq!(Step::of_for(guest_os, true, None, false), Step::Install);
        assert_eq!(
            Step::of_for(guest_os, true, Some((false, false)), false),
            Step::Install
        );
        assert_eq!(
            Step::of_for(guest_os, true, Some((true, false)), false),
            Step::Install
        );
        assert_eq!(
            Step::of_for(guest_os, true, Some((true, true)), false),
            Step::Save
        );
        assert_eq!(
            Step::of_for(guest_os, true, Some((true, true)), true),
            Step::Ready
        );
    }
}

mod forget;
mod quiet;
