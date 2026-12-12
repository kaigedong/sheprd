#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;
use crate::config::Theme;
use core::prelude::v1::test;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

struct Harness {
    open: Option<Dropdown>,
    picked: Rc<Cell<Option<usize>>>,
    opens: Rc<Cell<u32>>,
    enabled: bool,
    keys: Rc<RefCell<Vec<Key>>>,
}

fn options() -> Vec<Choice> {
    vec!["Top left".into(), "Top right".into(), "Bottom".into()]
}

impl Render for Harness {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::default();
        let picked = self.picked.clone();
        let opens = self.opens.clone();
        let keys = self.keys.clone();
        let routed = cx.entity().downgrade();
        let (opener, picker, dismisser) = (
            cx.entity().downgrade(),
            cx.entity().downgrade(),
            cx.entity().downgrade(),
        );
        div()
            .size_full()
            .relative()
            .p(px(40.))
            .on_key_down(move |event, _, cx| {
                let _ = routed.update(cx, |this, _| {
                    if let Some(open) = this.open.as_mut() {
                        keys.borrow_mut().push(open.key(event));
                    }
                });
            })
            .child(dropdown(
                &theme,
                "notif-position-control",
                "Top right",
                self.enabled,
                self.open.as_ref(),
                move |window, cx| {
                    opens.set(opens.get() + 1);
                    let _ = opener.update(cx, |this, cx| {
                        this.open = Some(Dropdown::open(
                            "notif-position-control",
                            options(),
                            1,
                            window,
                            cx,
                        ));
                        cx.notify();
                    });
                },
                move |index, _, cx| {
                    picked.set(Some(index));
                    let _ = picker.update(cx, |this, cx| {
                        this.open = None;
                        cx.notify();
                    });
                },
                move |_, cx| {
                    let _ = dismisser.update(cx, |this, cx| {
                        this.open = None;
                        cx.notify();
                    });
                },
            ))
    }
}

fn click_button(cx: &mut VisualTestContext) {
    let center = cx.debug_bounds("notif-position-control").unwrap().center();
    cx.simulate_click(center, Default::default());
}

fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

#[gpui::test]
fn dropdown_opens_picks_and_dismisses(cx: &mut TestAppContext) {
    let picked = Rc::new(Cell::new(None));
    let opens = Rc::new(Cell::new(0));
    let keys = Rc::new(RefCell::new(Vec::new()));
    let (view, cx) = cx.add_window_view(|_, _| Harness {
        open: None,
        picked: picked.clone(),
        opens: opens.clone(),
        enabled: true,
        keys: keys.clone(),
    });
    draw(cx);
    click_button(cx);
    draw(cx);
    let option = cx
        .debug_bounds("notif-position-control-option-2")
        .expect("list open");
    let anchor = cx.debug_bounds("notif-position-control").unwrap();
    assert!(option.top() >= anchor.bottom(), "list below the button");
    let list = cx.debug_bounds("notif-position-control-list").unwrap();
    assert!(
        list.top() >= anchor.bottom(),
        "{list:?} overlaps {anchor:?}"
    );
    cx.simulate_click(option.center(), Default::default());
    draw(cx);
    assert_eq!(picked.get(), Some(2));
    view.read_with(cx, |view, _| assert!(view.open.is_none()));

    // Clicking far from the list closes it without picking.
    picked.set(None);
    click_button(cx);
    draw(cx);
    view.read_with(cx, |view, _| assert!(view.open.is_some()));
    cx.simulate_click(point(px(700.), px(500.)), Default::default());
    draw(cx);
    view.read_with(cx, |view, _| assert!(view.open.is_none()));
    assert_eq!(picked.get(), None);

    // A second click on the button closes the list and leaves it closed.
    opens.set(0);
    click_button(cx);
    draw(cx);
    assert_eq!(opens.get(), 1);
    click_button(cx);
    draw(cx);
    view.read_with(cx, |view, _| assert!(view.open.is_none()));
    assert_eq!(opens.get(), 1, "closing click must not reopen");
    assert!(cx.debug_bounds("notif-position-control-option-0").is_none());

    // A press on the open button that is released elsewhere leaves no stale
    // flag: the next real click on the closed button still opens.
    click_button(cx);
    draw(cx);
    let center = cx.debug_bounds("notif-position-control").unwrap().center();
    cx.simulate_mouse_down(center, MouseButton::Left, Default::default());
    cx.simulate_mouse_up(
        point(px(700.), px(500.)),
        MouseButton::Left,
        Default::default(),
    );
    draw(cx);
    view.read_with(cx, |view, _| assert!(view.open.is_none()));
    opens.set(0);
    click_button(cx);
    draw(cx);
    assert_eq!(
        opens.get(),
        1,
        "stale closing flag must not swallow the open"
    );
    view.read_with(cx, |view, _| assert!(view.open.is_some()));
    click_button(cx);
    draw(cx);

    // Keyboard focus and routing.
    click_button(cx);
    draw(cx);
    let focus = view.read_with(cx, |view, _| view.open.as_ref().unwrap().focus().clone());
    cx.update(|window, _| assert!(focus.is_focused(window), "list holds focus"));
    cx.simulate_keystrokes("down");
    view.read_with(cx, |view, _| {
        assert_eq!(view.open.as_ref().unwrap().selected, 2)
    });
    assert_eq!(*keys.borrow(), vec![Key::Moved]);
    view.update(cx, |view, _| {
        let open = view.open.as_mut().unwrap();
        let key = |s: &str| KeyDownEvent {
            keystroke: crate::keymap::parse_keystroke(s).unwrap(),
            is_held: false,
            prefer_character_input: false,
        };
        assert_eq!(open.key(&key("down")), Key::Moved);
        assert_eq!(open.selected, 0, "wraps");
        assert_eq!(open.key(&key("up")), Key::Moved);
        assert_eq!(open.selected, 2);
        assert_eq!(open.key(&key("enter")), Key::Picked(2));
        assert_eq!(open.key(&key("escape")), Key::Dismissed);
        assert_eq!(open.key(&key("a")), Key::Ignored);
    });
    // Enter on an out-of-range selection picks nothing.
    view.update(cx, |view, _| {
        let open = view.open.as_mut().unwrap();
        open.selected = 9;
        let enter = KeyDownEvent {
            keystroke: Keystroke::parse("enter").unwrap(),
            is_held: false,
            prefer_character_input: false,
        };
        assert_eq!(open.key(&enter), Key::Moved);
    });

    // A disabled dropdown never shows its list.
    view.update(cx, |view, _| view.enabled = false);
    draw(cx);
    assert!(cx.debug_bounds("notif-position-control-option-0").is_none());
}

/// A long list draws only the rows in view, and each row's detail sits
/// beside its label at the trailing edge.
#[gpui::test]
fn a_long_list_draws_only_its_visible_rows_with_their_details(cx: &mut TestAppContext) {
    struct Long(Option<Dropdown>);
    impl Render for Long {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().p(px(40.)).child(dropdown(
                &Theme::default(),
                "long",
                "branch-000",
                true,
                self.0.as_ref(),
                |_, _| {},
                |_, _, _| {},
                |_, _| {},
            ))
        }
    }
    let (view, cx) = cx.add_window_view(|_, _| Long(None));
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let choices = (0..500)
                .map(|index| Choice {
                    label: format!("branch-{index:03}").into(),
                    detail: Some(format!("{index:07}").into()),
                })
                .collect();
            view.0 = Some(Dropdown::open("long", choices, 0, window, cx));
        })
    });
    draw(cx);
    draw(cx);
    let list = cx.debug_bounds("long-list").expect("list open");
    assert!(list.size.height <= px(LIST_MAX_HEIGHT + 20.), "{list:?}");
    let first = cx.debug_bounds("long-option-0").expect("first row drawn");
    assert!(
        cx.debug_bounds("long-option-499").is_none(),
        "off-screen rows are not drawn"
    );
    assert!(first.top() >= list.top() && first.bottom() <= list.bottom());

    // Moving to the last row scrolls it into view.
    view.update(cx, |view, _| {
        let open = view.0.as_mut().unwrap();
        open.selected = 498;
        let up = KeyDownEvent {
            keystroke: Keystroke::parse("down").unwrap(),
            is_held: false,
            prefer_character_input: false,
        };
        assert_eq!(open.key(&up), Key::Moved);
        assert_eq!(open.selected, 499);
    });
    draw(cx);
    draw(cx);
    let last = cx
        .debug_bounds("long-option-499")
        .expect("scrolled into view");
    let list = cx.debug_bounds("long-list").unwrap();
    assert!(last.bottom() <= list.bottom() + px(1.), "{last:?} {list:?}");
}

/// The list is as wide as its widest row, every detail sits at the trailing
/// edge, and the button's chevron is centred on its height.
#[gpui::test]
fn rows_fit_the_list_and_details_line_up_at_its_edge(cx: &mut TestAppContext) {
    struct Rows(Option<Dropdown>);
    impl Render for Rows {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().p(px(40.)).child(
                dropdown(
                    &Theme::default(),
                    "rows",
                    "HEAD (feat/worktree-base)",
                    true,
                    self.0.as_ref(),
                    |_, _| {},
                    |_, _, _| {},
                    |_, _| {},
                )
                .w(px(500.)),
            )
        }
    }
    let (view, cx) = cx.add_window_view(|_, _| Rows(None));
    draw(cx);
    let button = cx.debug_bounds("rows").unwrap();
    let chevron = cx.debug_bounds("rows-chevron").unwrap();
    assert!(
        (chevron.center().y - button.center().y).abs() <= px(1.),
        "{chevron:?} {button:?}"
    );
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            // Invisible marks, such as Fluent's isolation marks around a
            // translated label's branch, make the first row count the most
            // characters, while the last is the wider one in any font.
            let marked = format!("HEAD ({})", "\u{2068}\u{2069}".repeat(8));
            let choices = [
                (marked.as_str(), "7b080f2"),
                ("main", "7b42d25"),
                ("MMMMMMMMMMMMMM", "7b42d25"),
            ]
            .into_iter()
            .map(|(label, detail)| Choice {
                label: label.into(),
                detail: Some(detail.into()),
            })
            .collect();
            view.0 = Some(Dropdown::open("rows", choices, 0, window, cx));
        })
    });
    draw(cx);
    draw(cx);
    let list = cx.debug_bounds("rows-list").unwrap();
    let rows: Vec<_> = (0..3)
        .map(|index| {
            cx.debug_bounds(format!("rows-option-{index}").leak())
                .unwrap()
        })
        .collect();
    let details: Vec<_> = (0..3)
        .map(|index| {
            cx.debug_bounds(format!("rows-option-{index}-detail").leak())
                .unwrap()
        })
        .collect();
    let labels: Vec<_> = (0..3)
        .map(|index| {
            cx.debug_bounds(format!("rows-option-{index}-label").leak())
                .unwrap()
        })
        .collect();
    // As wide as its widest row and no wider, whatever room it is given:
    // the row's label, gap, and detail, the row's padding, and the list's
    // padding and border.
    let widest = labels
        .iter()
        .zip(&details)
        .map(|(label, detail)| label.size.width + px(16.) + detail.size.width)
        .fold(px(0.), |widest, width| widest.max(width));
    let frame = px(8. * 2. + 4. * 2. + 2.);
    assert!(
        (list.size.width - (widest + frame)).abs() <= px(2.),
        "{list:?} for rows needing {widest:?}"
    );
    for (row, detail) in rows.iter().zip(&details) {
        assert!(row.right() <= list.right(), "{row:?} inside {list:?}");
        assert_eq!(row.size.width, rows[0].size.width, "rows span the list");
        assert!(
            detail.right() <= row.right(),
            "{detail:?} cut off in {row:?}"
        );
        assert!(
            (detail.right() - details[0].right()).abs() <= px(1.),
            "details line up at the trailing edge"
        );
    }
}

/// In a right-to-left language the button and every row mirror: the label
/// starts at the right-hand edge, and the chevron and details sit at the
/// left-hand one.
#[gpui::test]
fn the_button_and_rows_mirror_right_to_left(cx: &mut TestAppContext) {
    struct Mirrored(Option<Dropdown>);
    impl Render for Mirrored {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().p(px(40.)).child(
                dropdown(
                    &Theme::default(),
                    "mirrored",
                    div()
                        .debug_selector(|| "mirrored-label".into())
                        .child("main"),
                    true,
                    self.0.as_ref(),
                    |_, _| {},
                    |_, _, _| {},
                    |_, _| {},
                )
                .w(px(300.)),
            )
        }
    }
    crate::i18n::show(&sheprd_i18n::Pseudo::Bidi.locale());
    let (view, cx) = cx.add_window_view(|_, _| Mirrored(None));
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let choices = vec![Choice {
                label: "main".into(),
                detail: Some("7b42d25".into()),
            }];
            view.0 = Some(Dropdown::open("mirrored", choices, 0, window, cx));
        })
    });
    draw(cx);
    draw(cx);
    let label = cx.debug_bounds("mirrored-label").unwrap();
    let chevron = cx.debug_bounds("mirrored-chevron").unwrap();
    let row_label = cx.debug_bounds("mirrored-option-0-label").unwrap();
    let detail = cx.debug_bounds("mirrored-option-0-detail").unwrap();
    crate::i18n::show(&sheprd_i18n::Locale::FALLBACK);
    assert!(
        chevron.right() <= label.left(),
        "{chevron:?} before {label:?}"
    );
    assert!(
        detail.right() <= row_label.left(),
        "{detail:?} before {row_label:?}"
    );
}

/// Rows rank by their width, not their characters: nine long rows of
/// narrow letters do not crowd a shorter, wider row out of the measure,
/// and an invisible mark takes no room.
#[test]
fn rows_rank_by_their_width() {
    let choice = |label: &str| Choice {
        label: label.to_owned().into(),
        detail: Some("7b42d25".into()),
    };
    let choices: Vec<Choice> = std::iter::once(choice("WWWWWWWWWWWW"))
        .chain((0..9).map(|index| choice(&format!("{}{index}", "i".repeat(30)))))
        .chain([choice(&format!("i{}", "\u{2068}\u{2069}".repeat(40)))])
        .collect();
    // As a proportional face measures: W is four times as wide as i.
    let width = |run: &str, _detail: bool| -> f32 {
        run.chars()
            .map(|ch| match ch {
                'W' => 4.,
                'i' | '0'..='9' => 1.,
                _ => 1.,
            })
            .sum()
    };
    let ranked = by_width(&choices, width);
    assert_eq!(ranked[0], 0, "the wide row leads: {ranked:?}");
    assert_eq!(ranked.last(), Some(&10), "invisible marks take no room");
    assert!(
        by_characters(&choices)[..SIZERS]
            .iter()
            .all(|index| *index != 0)
    );
}
