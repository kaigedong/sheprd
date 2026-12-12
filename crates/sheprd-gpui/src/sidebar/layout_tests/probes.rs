use super::*;

#[test]
fn native_child_probe_reports_geometry_and_glyph_failures_without_panicking() {
    use crate::config::{Density, LayoutMode, Style};
    // Rounded rows move content in by the highlight's inset, the density's
    // gap, on both edges. Worktrees step in as far as the default sidebar
    // width allows.
    for (mode, left, width) in [
        (LayoutMode::from(Density::Comfortable), 49., 170.),
        (LayoutMode::from(Density::Normal), 40., 183.),
        (LayoutMode::from(Density::Compact), 34., 191.),
        (
            LayoutMode::new(Density::Comfortable, Style::Rounded),
            57.,
            154.,
        ),
        (LayoutMode::new(Density::Normal, Style::Rounded), 46., 171.),
        (LayoutMode::new(Density::Compact, Style::Rounded), 38., 183.),
    ] {
        let bounds = Bounds::new(point(px(left), px(100.)), size(px(width), px(16.)));
        let mut probe = PaintedText {
            bounds,
            mask: bounds,
            cached: "sidebar-child".into(),
            glyph_text: "sidebar-child".into(),
            width: px(94.),
            clipped: false,
        };
        probe.verify_child("sidebar-child", mode, 0., 1.).unwrap();
        probe.bounds.size.width -= px(1.);
        let error = probe
            .verify_child("sidebar-child", mode, 0., 1.)
            .unwrap_err();
        assert!(error.to_string().contains("child label width: actual"));
        assert!(error.to_string().contains("expected"));
        probe.bounds = bounds;
        probe.clipped = true;
        assert!(
            probe
                .verify_child("sidebar-child", mode, 0., 1.)
                .unwrap_err()
                .to_string()
                .contains("clipped")
        );
        probe.clipped = false;
        probe.glyph_text = "sidebar-chil".into();
        assert!(
            probe
                .verify_child("sidebar-child", mode, 0., 1.)
                .unwrap_err()
                .to_string()
                .contains("cached text")
        );
        probe.glyph_text = "sidebar-child-with-…".into();
        probe.cached.clone_from(&probe.glyph_text);
        probe.width = px(width - 5.);
        probe
            .verify_child(
                "sidebar-child-with-a-long-readable-branch-name",
                mode,
                0.,
                1.,
            )
            .unwrap();
        probe.width = px(50.);
        assert!(
            probe
                .verify_child(
                    "sidebar-child-with-a-long-readable-branch-name",
                    mode,
                    0.,
                    1.
                )
                .unwrap_err()
                .to_string()
                .contains("did not fill")
        );
    }
}

#[test]
fn native_probe_failure_survives_later_frames_and_keeps_its_source() {
    let mut probes = PaintedProbes::default();
    probes.record(
        "first label".into(),
        Err(std::io::Error::from(std::io::ErrorKind::InvalidData).into()),
    );
    probes.0.clear();
    probes.record("later label".into(), Err(anyhow::anyhow!("later failure")));
    let error = probes.check().unwrap_err();
    assert!(error.to_string().contains("first label"));
    assert_eq!(
        error.downcast_ref::<std::io::Error>().unwrap().kind(),
        std::io::ErrorKind::InvalidData
    );
    assert!(probes.check().is_ok());
}
